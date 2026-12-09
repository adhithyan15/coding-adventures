// SPDX-License-Identifier: Apache-2.0
//
// Reviewed Mozilla public-Web-PKI trust-anchor snapshot data.
//
// This library parses only its repository-pinned canonical anchor
// snapshot. It is not a certificate parser, path validator,
// signature verifier, trust decision, TLS stack, or network
// transport.

import 'dart:convert';
import 'dart:typed_data';

import 'snapshot_data.dart';

/// The reviewed upstream release.
const String upstreamRelease = '1.0.9';

/// The reviewed upstream tag.
const String upstreamTag = 'v/1.0.9';

/// The reviewed upstream commit.
const String upstreamCommit = '0a553dbc8b3f18ea05c4f881cffa3f2d005d0d30';

/// The crates.io archive digest the snapshot was reviewed against.
const String cratesIoArchiveSha256 =
    '7dcd9d09a39985f5344844e66b0c530a33843579125f23e21e9f0f220850f22a';

/// The independently reviewed root count.
const int reviewedRootCount = 121;

/// The sha256 of the reviewed snapshot bytes.
const String rootSetSha256 =
    '0aa729fbb339061e8aad2e49fefd83674cd6b2e45eeb586c0d456cf33b70dc01';

final Uint8List _magic =
    Uint8List.fromList('webpki-roots-canonical-v1\x00'.codeUnits);

final Uint8List _snapshotBytes = base64Decode(snapshotBase64);

/// Stable snapshot parse failures.
enum TrustAnchorSnapshotErrorKind {
  invalidMagic,
  truncated,
  lengthOverflow,
  emptySubject,
  emptySubjectPublicKeyInfo,
  invalidNameConstraintsFlag,
  emptyNameConstraints,
  rootCountMismatch;

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug => switch (this) {
        TrustAnchorSnapshotErrorKind.invalidMagic => 'InvalidMagic',
        TrustAnchorSnapshotErrorKind.truncated => 'Truncated',
        TrustAnchorSnapshotErrorKind.lengthOverflow => 'LengthOverflow',
        TrustAnchorSnapshotErrorKind.emptySubject => 'EmptySubject',
        TrustAnchorSnapshotErrorKind.emptySubjectPublicKeyInfo =>
          'EmptySubjectPublicKeyInfo',
        TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag =>
          'InvalidNameConstraintsFlag',
        TrustAnchorSnapshotErrorKind.emptyNameConstraints =>
          'EmptyNameConstraints',
        TrustAnchorSnapshotErrorKind.rootCountMismatch => 'RootCountMismatch',
      };
}

/// A snapshot parse failure: a kind and a local byte offset.
///
/// The rendering carries the reference `Display` text (Dart has
/// a single rendering channel).
final class TrustAnchorSnapshotError implements Exception {
  const TrustAnchorSnapshotError(this.kind, this.offset);

  /// The failure kind.
  final TrustAnchorSnapshotErrorKind kind;

  /// The local byte offset of the failure.
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is TrustAnchorSnapshotError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'trust-anchor snapshot error ${kind._debug} at byte $offset';
}

/// One borrowed trust anchor.
///
/// Field views alias the snapshot bytes (the reference `&[u8]`
/// borrows); callers must not mutate borrowed bytes. There is
/// deliberately no rendering mirror: the reference `Debug`
/// spells out every anchor byte, which runs to hundreds of
/// bytes per anchor and is pinned nowhere.
final class TrustAnchor {
  const TrustAnchor({
    required this.subject,
    required this.subjectPublicKeyInfo,
    required this.nameConstraints,
  });

  /// The DER subject.
  final Uint8List subject;

  /// The DER subject public key info.
  final Uint8List subjectPublicKeyInfo;

  /// The DER name constraints, when present.
  final Uint8List? nameConstraints;

  @override
  bool operator ==(Object other) =>
      other is TrustAnchor &&
      _bytesEqual(other.subject, subject) &&
      _bytesEqual(other.subjectPublicKeyInfo, subjectPublicKeyInfo) &&
      (other.nameConstraints == null) == (nameConstraints == null) &&
      (nameConstraints == null ||
          _bytesEqual(other.nameConstraints!, nameConstraints!));

  @override
  int get hashCode => Object.hash(
        Object.hashAll(subject),
        Object.hashAll(subjectPublicKeyInfo),
        nameConstraints == null ? null : Object.hashAll(nameConstraints!),
      );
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

/// A canonical snapshot: bytes plus an independently reviewed
/// root count.
final class TrustAnchorSnapshot {
  /// Parse a canonical snapshot with an independently reviewed
  /// root count.
  ///
  /// This constructor parses data; it does not grant trust to
  /// caller input. The bytes are borrowed, never copied.
  TrustAnchorSnapshot.fromBytes(this._encoded, this.expectedCount);

  final Uint8List _encoded;

  /// The borrowed snapshot bytes.
  Uint8List get encoded => _encoded;

  /// The independently reviewed root count.
  final int expectedCount;

  /// Lazily parse the anchors in order. The first failure
  /// throws, and the iteration ends there.
  Iterable<TrustAnchor> iter() sync* {
    final parser = _Parser(_encoded);
    if (!parser.magicOk) {
      throw const TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.invalidMagic,
        0,
      );
    }
    while (parser.offset < parser.length) {
      yield parser.parseAnchor();
    }
  }

  /// Parse every anchor and check the reviewed root count.
  void validate() {
    // Every entry consumes at least 17 bytes, so the count
    // cannot overflow: it stays below length / 17.
    var count = 0;
    for (final _ in iter()) {
      count += 1;
    }
    if (count != expectedCount) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.rootCountMismatch,
        _encoded.length,
      );
    }
  }
}

/// Return the exact reviewed `webpki-roots` 1.0.9 snapshot.
///
/// Each call hands out a fresh copy: the reference `&'static
/// [u8]` cannot be mutated through the borrow, and a shared
/// Dart buffer could, so the copy keeps the reviewed bytes
/// unpoisonable.
TrustAnchorSnapshot reviewedWebpkiRoots() => TrustAnchorSnapshot.fromBytes(
      Uint8List.fromList(_snapshotBytes),
      reviewedRootCount,
    );

class _Parser {
  _Parser(this.encoded)
      : magicOk = _hasMagic(encoded),
        offset = 0 {
    if (magicOk) {
      offset = _magic.length;
    }
  }

  final Uint8List encoded;
  final bool magicOk;
  int offset;

  int get length => encoded.length;

  ({int hi, int lo}) takeU64() {
    final start = offset;
    // Subtract from the length: the check itself must not wrap.
    if (start > length - 8) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        start,
      );
    }
    offset = start + 8;
    return (
      hi: (encoded[start] << 24) |
          (encoded[start + 1] << 16) |
          (encoded[start + 2] << 8) |
          encoded[start + 3],
      lo: (encoded[start + 4] << 24) |
          (encoded[start + 5] << 16) |
          (encoded[start + 6] << 8) |
          encoded[start + 7],
    );
  }

  Uint8List takeBytes(int hi, int lo) {
    final start = offset;
    // The reference `offset.checked_add(length)` in halves: the
    // partial sums stay below 2^33, so no check can wrap.
    final sumLo = (start & 0xffffffff) + lo;
    final sumHi = (start >> 32) + hi + (sumLo >> 32);
    if (sumHi > 0xffffffff) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.lengthOverflow,
        start,
      );
    }
    if (hi >= 0x80000000) {
      // Lengths at or above 2^63 passed the overflow check, so
      // the reference falls through to the bounds check — which
      // cannot succeed, since no list reaches 2^63 bytes.
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        start,
      );
    }
    final byteLength = (hi << 32) | lo;
    // Subtract from the length: the check itself must not wrap.
    if (byteLength > length - start) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        start,
      );
    }
    offset = start + byteLength;
    return Uint8List.view(
      encoded.buffer,
      encoded.offsetInBytes + start,
      byteLength,
    );
  }

  TrustAnchor parseAnchor() {
    final subjectOffset = offset;
    final subjectLength = takeU64();
    final subject = takeBytes(subjectLength.hi, subjectLength.lo);
    if (subject.isEmpty) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.emptySubject,
        subjectOffset,
      );
    }

    final keyOffset = offset;
    final keyLength = takeU64();
    final subjectPublicKeyInfo = takeBytes(keyLength.hi, keyLength.lo);
    if (subjectPublicKeyInfo.isEmpty) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.emptySubjectPublicKeyInfo,
        keyOffset,
      );
    }

    final flagOffset = offset;
    if (flagOffset >= length) {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.truncated,
        flagOffset,
      );
    }
    final flag = encoded[flagOffset];
    offset = flagOffset + 1;
    final Uint8List? nameConstraints;
    if (flag == 0) {
      nameConstraints = null;
    } else if (flag == 1) {
      final constraintsOffset = offset;
      final constraintsLength = takeU64();
      final constraints = takeBytes(constraintsLength.hi, constraintsLength.lo);
      if (constraints.isEmpty) {
        throw TrustAnchorSnapshotError(
          TrustAnchorSnapshotErrorKind.emptyNameConstraints,
          constraintsOffset,
        );
      }
      nameConstraints = constraints;
    } else {
      throw TrustAnchorSnapshotError(
        TrustAnchorSnapshotErrorKind.invalidNameConstraintsFlag,
        flagOffset,
      );
    }

    return TrustAnchor(
      subject: subject,
      subjectPublicKeyInfo: subjectPublicKeyInfo,
      nameConstraints: nameConstraints,
    );
  }
}

bool _hasMagic(Uint8List encoded) {
  if (encoded.length < _magic.length) {
    return false;
  }
  for (var i = 0; i < _magic.length; i++) {
    if (encoded[i] != _magic[i]) {
      return false;
    }
  }
  return true;
}
