// SPDX-License-Identifier: Apache-2.0
//
// RFC 5280 certificate and OCSP time values: exact UTCTime and
// GeneralizedTime spelling, century, tag-selection, and calendar
// rules. This library never asks a clock whether a decoded
// instant is current.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show TagClass;

const int _utcTimeTag = 23;
const int _generalizedTimeTag = 24;
const int _utcTimeLength = 13;
const int _generalizedTimeLength = 15;

/// Which RFC 5280 ASN.1 alternative carried the decoded instant.
enum X509TimeEncoding {
  utcTime,
  generalizedTime,
}

/// Stable failure categories. No variant stores certificate bytes.
sealed class X509TimeErrorKind {
  const X509TimeErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509TimeError] rendering.
  String get _debug;
}

final class TimeUnexpectedTag extends X509TimeErrorKind {
  const TimeUnexpectedTag();

  @override
  String get _debug => 'UnexpectedTag';

  @override
  bool operator ==(Object other) => other is TimeUnexpectedTag;

  @override
  int get hashCode => 0;
}

final class TimeInvalidLength extends X509TimeErrorKind {
  const TimeInvalidLength();

  @override
  String get _debug => 'InvalidLength';

  @override
  bool operator ==(Object other) => other is TimeInvalidLength;

  @override
  int get hashCode => 1;
}

final class TimeMissingZulu extends X509TimeErrorKind {
  const TimeMissingZulu();

  @override
  String get _debug => 'MissingZulu';

  @override
  bool operator ==(Object other) => other is TimeMissingZulu;

  @override
  int get hashCode => 2;
}

final class TimeNonDigit extends X509TimeErrorKind {
  const TimeNonDigit();

  @override
  String get _debug => 'NonDigit';

  @override
  bool operator ==(Object other) => other is TimeNonDigit;

  @override
  int get hashCode => 3;
}

final class TimeGeneralizedTimeBefore2050 extends X509TimeErrorKind {
  const TimeGeneralizedTimeBefore2050();

  @override
  String get _debug => 'GeneralizedTimeBefore2050';

  @override
  bool operator ==(Object other) => other is TimeGeneralizedTimeBefore2050;

  @override
  int get hashCode => 4;
}

final class TimeInvalidMonth extends X509TimeErrorKind {
  const TimeInvalidMonth();

  @override
  String get _debug => 'InvalidMonth';

  @override
  bool operator ==(Object other) => other is TimeInvalidMonth;

  @override
  int get hashCode => 5;
}

final class TimeInvalidDay extends X509TimeErrorKind {
  const TimeInvalidDay();

  @override
  String get _debug => 'InvalidDay';

  @override
  bool operator ==(Object other) => other is TimeInvalidDay;

  @override
  int get hashCode => 6;
}

final class TimeInvalidHour extends X509TimeErrorKind {
  const TimeInvalidHour();

  @override
  String get _debug => 'InvalidHour';

  @override
  bool operator ==(Object other) => other is TimeInvalidHour;

  @override
  int get hashCode => 7;
}

final class TimeInvalidMinute extends X509TimeErrorKind {
  const TimeInvalidMinute();

  @override
  String get _debug => 'InvalidMinute';

  @override
  bool operator ==(Object other) => other is TimeInvalidMinute;

  @override
  int get hashCode => 8;
}

final class TimeInvalidSecond extends X509TimeErrorKind {
  const TimeInvalidSecond();

  @override
  String get _debug => 'InvalidSecond';

  @override
  bool operator ==(Object other) => other is TimeInvalidSecond;

  @override
  int get hashCode => 9;
}

/// A redacted profile-time failure at a local DER byte offset.
final class X509TimeError implements Exception {
  const X509TimeError(this.kind, this.offset);

  final X509TimeErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509TimeError && other.kind == kind && other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() => 'X.509 time error ${kind._debug} at byte $offset';
}

/// One completely validated RFC 5280 time value.
///
/// Plain fields instead of an epoch count avoid platform date
/// APIs, timezone databases, overflow-prone unit conversion, and
/// an ambient clock.
final class X509Time {
  const X509Time._({
    required this.encoding,
    required this.year,
    required this.month,
    required this.day,
    required this.hour,
    required this.minute,
    required this.second,
  });

  final X509TimeEncoding encoding;
  final int year;
  final int month;
  final int day;
  final int hour;
  final int minute;
  final int second;

  /// Compare two validated instants without consulting an ambient
  /// clock: negative when earlier, zero when field-equal (either
  /// encoding), positive when later.
  int compareFields(X509Time other) {
    if (year != other.year) {
      return year < other.year ? -1 : 1;
    }
    if (month != other.month) {
      return month < other.month ? -1 : 1;
    }
    if (day != other.day) {
      return day < other.day ? -1 : 1;
    }
    if (hour != other.hour) {
      return hour < other.hour ? -1 : 1;
    }
    if (minute != other.minute) {
      return minute < other.minute ? -1 : 1;
    }
    if (second != other.second) {
      return second < other.second ? -1 : 1;
    }
    return 0;
  }

  @override
  bool operator ==(Object other) =>
      other is X509Time &&
      other.encoding == encoding &&
      other.year == year &&
      other.month == month &&
      other.day == day &&
      other.hour == hour &&
      other.minute == minute &&
      other.second == second;

  @override
  int get hashCode =>
      Object.hash(encoding, year, month, day, hour, minute, second);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'X509Time { encoding: ${_encodingDebug(encoding)}, year: $year, '
      'month: $month, day: $day, hour: $hour, minute: $minute, '
      'second: $second }';

  static String _encodingDebug(X509TimeEncoding encoding) => switch (encoding) {
        X509TimeEncoding.utcTime => 'UtcTime',
        X509TimeEncoding.generalizedTime => 'GeneralizedTime',
      };
}

/// Decode one exact RFC 5280 UTCTime or GeneralizedTime element.
X509Time decodeX509Time(Asn1Element element) {
  final tag = element.tag;
  if (tag.tagClass != TagClass.universal || tag.constructed) {
    throw const X509TimeError(TimeUnexpectedTag(), 0);
  }
  return switch (tag.number) {
    _utcTimeTag => _decodeUtcTime(element),
    _generalizedTimeTag => _decodeCertificateGeneralizedTime(element),
    _ => throw const X509TimeError(TimeUnexpectedTag(), 0),
  };
}

/// Decode one exact RFC 5280 GeneralizedTime wire value.
///
/// RFC 6960 uses this fixed `YYYYMMDDHHMMSSZ` form for OCSP
/// timestamps including dates before 2050, so this entry point
/// enforces the exact tag, spelling, and Gregorian fields
/// without the certificate-validity choice reserving
/// GeneralizedTime for 2050 and later.
X509Time decodeX509GeneralizedTime(Asn1Element element) {
  final tag = element.tag;
  if (tag.tagClass != TagClass.universal ||
      tag.constructed ||
      tag.number != _generalizedTimeTag) {
    throw const X509TimeError(TimeUnexpectedTag(), 0);
  }
  return _decodeGeneralizedTimeContents(element);
}

X509Time _decodeUtcTime(Asn1Element element) {
  final value = _requireShape(element, _utcTimeLength);
  final valueOffset = element.header.length;
  final shortYear = _parseDigits(value, 0, 2, valueOffset);
  final year = shortYear >= 50 ? 1900 + shortYear : 2000 + shortYear;
  return _decodeFields(X509TimeEncoding.utcTime, year, value, 2, valueOffset);
}

X509Time _decodeCertificateGeneralizedTime(Asn1Element element) {
  final time = _decodeGeneralizedTimeContents(element);
  if (time.year < 2050) {
    throw X509TimeError(
        const TimeGeneralizedTimeBefore2050(), element.header.length);
  }
  return time;
}

X509Time _decodeGeneralizedTimeContents(Asn1Element element) {
  final value = _requireShape(element, _generalizedTimeLength);
  final valueOffset = element.header.length;
  final year = _parseDigits(value, 0, 4, valueOffset);
  return _decodeFields(
      X509TimeEncoding.generalizedTime, year, value, 4, valueOffset);
}

Uint8List _requireShape(Asn1Element element, int expectedLength) {
  final value = element.value;
  final valueOffset = element.header.length;
  if (value.length != expectedLength) {
    throw X509TimeError(const TimeInvalidLength(), valueOffset);
  }
  if (value.last != 0x5a) {
    throw X509TimeError(
        const TimeMissingZulu(), valueOffset + value.length - 1);
  }
  return value;
}

X509Time _decodeFields(
  X509TimeEncoding encoding,
  int year,
  Uint8List value,
  int fieldStart,
  int valueOffset,
) {
  final monthOffset = fieldStart;
  final dayOffset = monthOffset + 2;
  final hourOffset = dayOffset + 2;
  final minuteOffset = hourOffset + 2;
  final secondOffset = minuteOffset + 2;

  // Parse and validate in wire order. Besides making offsets
  // intuitive, this prevents a later malformed field from
  // masking an earlier invalid one.
  final month = _parseDigits(value, monthOffset, 2, valueOffset);
  if (month < 1 || month > 12) {
    throw X509TimeError(const TimeInvalidMonth(), valueOffset + monthOffset);
  }

  final day = _parseDigits(value, dayOffset, 2, valueOffset);
  if (day == 0 || day > _daysInMonth(year, month)) {
    throw X509TimeError(const TimeInvalidDay(), valueOffset + dayOffset);
  }

  final hour = _parseDigits(value, hourOffset, 2, valueOffset);
  if (hour > 23) {
    throw X509TimeError(const TimeInvalidHour(), valueOffset + hourOffset);
  }

  final minute = _parseDigits(value, minuteOffset, 2, valueOffset);
  if (minute > 59) {
    throw X509TimeError(const TimeInvalidMinute(), valueOffset + minuteOffset);
  }

  final second = _parseDigits(value, secondOffset, 2, valueOffset);
  if (second > 59) {
    throw X509TimeError(const TimeInvalidSecond(), valueOffset + secondOffset);
  }

  return X509Time._(
    encoding: encoding,
    year: year,
    month: month,
    day: day,
    hour: hour,
    minute: minute,
    second: second,
  );
}

int _parseDigits(Uint8List value, int start, int length, int valueOffset) {
  var parsed = 0;
  for (var i = 0; i < length; i++) {
    final byte = value[start + i];
    if (byte < 0x30 || byte > 0x39) {
      throw X509TimeError(const TimeNonDigit(), valueOffset + start + i);
    }
    parsed = parsed * 10 + (byte - 0x30);
  }
  return parsed;
}

int _daysInMonth(int year, int month) {
  // The month is already proven 1..=12, so the reference's
  // unreachable catch-all arm is spelled as a final else: every
  // branch below is taken by some calendar month.
  if (month == 2) {
    return _isLeapYear(year) ? 29 : 28;
  }
  if (month == 4 || month == 6 || month == 9 || month == 11) {
    return 30;
  }
  return 31;
}

bool _isLeapYear(int year) =>
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
