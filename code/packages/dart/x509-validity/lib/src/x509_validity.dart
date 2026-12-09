// SPDX-License-Identifier: Apache-2.0
//
// RFC 5280 certificate Validity values: the ordered two-time
// interval with inclusive-endpoint classification. This library
// owns neither a clock nor the rest of the certificate schema.

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_time/x509_time.dart' as time;

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` name is the Rust `{:?}` variant with a lowercase
/// initial (`unexpectedTag` vs `UnexpectedTag`), verified against
/// both enums.
String _rustVariant(String dartName) =>
    dartName[0].toUpperCase() + dartName.substring(1);

/// The Rust `{:?}` of an ASN.1 kind (with the framing payload).
String _asn1Debug(Asn1ErrorKind kind, DerErrorKind? framingKind) {
  final inner = _rustVariant(kind.name);
  if (kind != Asn1ErrorKind.framing || framingKind == null) {
    return inner;
  }
  return '$inner(${_rustVariant(framingKind.name)})';
}

/// The Rust `{:?}` of a time kind. The time lane keeps its own
/// spellings library-private, so they are re-spelled here through
/// an exhaustive switch: a new time kind is a compile error here,
/// never a silent mis-rendering.
String _timeDebug(time.X509TimeErrorKind kind) => switch (kind) {
      time.TimeUnexpectedTag() => 'UnexpectedTag',
      time.TimeInvalidLength() => 'InvalidLength',
      time.TimeMissingZulu() => 'MissingZulu',
      time.TimeNonDigit() => 'NonDigit',
      time.TimeGeneralizedTimeBefore2050() => 'GeneralizedTimeBefore2050',
      time.TimeInvalidMonth() => 'InvalidMonth',
      time.TimeInvalidDay() => 'InvalidDay',
      time.TimeInvalidHour() => 'InvalidHour',
      time.TimeInvalidMinute() => 'InvalidMinute',
      time.TimeInvalidSecond() => 'InvalidSecond',
    };

/// Stable failure categories. No category retains source bytes.
sealed class X509ValidityErrorKind {
  const X509ValidityErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509ValidityError] rendering.
  String get _debug;
}

final class ValidityStructure extends X509ValidityErrorKind {
  const ValidityStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is ValidityStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class MissingNotBefore extends X509ValidityErrorKind {
  const MissingNotBefore();

  @override
  String get _debug => 'MissingNotBefore';

  @override
  bool operator ==(Object other) => other is MissingNotBefore;

  @override
  int get hashCode => 0;
}

final class MissingNotAfter extends X509ValidityErrorKind {
  const MissingNotAfter();

  @override
  String get _debug => 'MissingNotAfter';

  @override
  bool operator ==(Object other) => other is MissingNotAfter;

  @override
  int get hashCode => 1;
}

final class ValidityTrailingElement extends X509ValidityErrorKind {
  const ValidityTrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is ValidityTrailingElement;

  @override
  int get hashCode => 2;
}

final class InvalidNotBefore extends X509ValidityErrorKind {
  const InvalidNotBefore(this.kind);

  final time.X509TimeErrorKind kind;

  @override
  String get _debug => 'InvalidNotBefore(${_timeDebug(kind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidNotBefore && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

final class InvalidNotAfter extends X509ValidityErrorKind {
  const InvalidNotAfter(this.kind);

  final time.X509TimeErrorKind kind;

  @override
  String get _debug => 'InvalidNotAfter(${_timeDebug(kind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidNotAfter && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

final class InvertedRange extends X509ValidityErrorKind {
  const InvertedRange();

  @override
  String get _debug => 'InvertedRange';

  @override
  bool operator ==(Object other) => other is InvertedRange;

  @override
  int get hashCode => 3;
}

/// A redacted validity failure at a byte offset local to the Validity element.
final class X509ValidityError implements Exception {
  const X509ValidityError(this.kind, this.offset);

  final X509ValidityErrorKind kind;
  final int offset;

  static X509ValidityError _structure(Asn1Exception error) => X509ValidityError(
        ValidityStructure(error.kind, error.framingKind),
        error.offset,
      );

  static X509ValidityError _childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return X509ValidityError(
      ValidityStructure(error.kind, error.framingKind),
      base + error.offset,
    );
  }

  static X509ValidityError _time(
    time.X509TimeError error,
    int childOffset,
    bool notBefore,
  ) {
    final kind =
        notBefore ? InvalidNotBefore(error.kind) : InvalidNotAfter(error.kind);
    return X509ValidityError(kind, childOffset + error.offset);
  }

  @override
  bool operator ==(Object other) =>
      other is X509ValidityError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() => 'X.509 validity error ${kind._debug} at byte $offset';
}

/// Classification of an explicit caller-supplied time against the interval.
enum X509ValidityStatus {
  notYetValid,
  valid,
  expired,
}

/// One ordered, inclusive RFC 5280 certificate validity interval.
final class X509Validity {
  const X509Validity._({
    required this.notBefore,
    required this.notAfter,
  });

  final time.X509Time notBefore;
  final time.X509Time notAfter;

  /// Classify one already-validated explicit time using inclusive endpoints.
  X509ValidityStatus classify(time.X509Time observed) {
    if (observed.compareFields(notBefore) < 0) {
      return X509ValidityStatus.notYetValid;
    }
    if (observed.compareFields(notAfter) > 0) {
      return X509ValidityStatus.expired;
    }
    return X509ValidityStatus.valid;
  }

  @override
  bool operator ==(Object other) =>
      other is X509Validity &&
      other.notBefore == notBefore &&
      other.notAfter == notAfter;

  @override
  int get hashCode => Object.hash(notBefore, notAfter);

  /// Byte-exact with the reference's derived `Debug`, nesting the
  /// time lane's own `Debug` mirror.
  @override
  String toString() =>
      'X509Validity { not_before: $notBefore, not_after: $notAfter }';
}

/// Decode one exact RFC 5280 `Validity` sequence.
X509Validity decodeX509Validity(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  late final Asn1Cursor fields;
  try {
    fields = decoder.sequence(element);
  } on Asn1Exception catch (error) {
    throw X509ValidityError._structure(error);
  }

  final notBeforeOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  late final Asn1Element notBeforeElement;
  try {
    final read = fields.read(decoder);
    if (read == null) {
      throw X509ValidityError(const MissingNotBefore(), notBeforeOffset);
    }
    notBeforeElement = read;
  } on Asn1Exception catch (error) {
    throw X509ValidityError._childStructure(
        error, valueOffset, notBeforeOffset);
  }
  late final time.X509Time notBefore;
  try {
    notBefore = time.decodeX509Time(notBeforeElement);
  } on time.X509TimeError catch (error) {
    throw X509ValidityError._time(error, notBeforeOffset, true);
  }

  final notAfterOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  late final Asn1Element notAfterElement;
  try {
    final read = fields.read(decoder);
    if (read == null) {
      throw X509ValidityError(const MissingNotAfter(), notAfterOffset);
    }
    notAfterElement = read;
  } on Asn1Exception catch (error) {
    throw X509ValidityError._childStructure(error, valueOffset, notAfterOffset);
  }
  late final time.X509Time notAfter;
  try {
    notAfter = time.decodeX509Time(notAfterElement);
  } on time.X509TimeError catch (error) {
    throw X509ValidityError._time(error, notAfterOffset, false);
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  try {
    if (fields.read(decoder) != null) {
      throw X509ValidityError(const ValidityTrailingElement(), trailingOffset);
    }
  } on Asn1Exception catch (error) {
    throw X509ValidityError._childStructure(error, valueOffset, trailingOffset);
  }
  // The trailing read just returned null, which the cursor reports
  // only on empty remaining input, so `finish` cannot fail here —
  // in the Rust reference either. No catch: an `Asn1Exception`
  // from this call is unreachable in both languages.
  fields.finish();

  if (notAfter.compareFields(notBefore) < 0) {
    throw X509ValidityError(const InvertedRange(), notAfterOffset);
  }

  return X509Validity._(notBefore: notBefore, notAfter: notAfter);
}

int _childOffset(int valueOffset, int valueLength, int remainingLength) =>
    valueOffset + (valueLength - remainingLength);
