/// Transport-agnostic DNS wire-format message codec.
///
/// Transcribed from the Rust `dns-message` crate: the same message
/// model, the same parse gates in the same order, the same
/// uncompressed serializer, and the same 9-variant error vocabulary
/// with `toString` mirroring the Rust `Debug` text (the source
/// defines no `Display`).
library;

import 'dart:convert';

/// Crate version this lane mirrors.
const String dnsVersion = '0.1.0';

const int _dnsHeaderLen = 12;
const int _maxLabelLen = 63;
const int _maxEncodedNameLen = 255;
const int _maxNamePointerHops = 128;

// NOTE: the source's MIN_QUESTION_WIRE_LEN / MIN_RECORD_WIRE_LEN feed
// only its parse-time preallocation hint, which has no observable
// behavior; growable Dart lists need no equivalent, so the lane omits
// them rather than transcribing dead constants.

/// A DNS domain name as human-readable labels.
final class DnsName {
  const DnsName({required this.labels});

  /// Parses a dotted ASCII DNS name; `.` (and any all-dots input, and
  /// the empty string) is the root name with no labels.
  ///
  /// Throws [Unsupported] for an empty internal label, [LabelTooLong]
  /// for a label over 63 bytes, [NonAsciiLabel] for non-ASCII labels,
  /// and [NameTooLong] past the 255-byte wire limit.
  factory DnsName.fromAscii(String input) {
    final trimmed = input.replaceAll(RegExp(r'\.+$'), '');
    if (input == '.' || trimmed.isEmpty) {
      return const DnsName(labels: []);
    }
    final labels = <String>[];
    for (final label in trimmed.split('.')) {
      if (label.isEmpty) {
        throw const Unsupported('empty DNS label');
      }
      _validateLabel(utf8.encode(label));
      labels.add(label);
    }
    final name = DnsName(labels: labels);
    _validateEncodedNameLen(name);
    return name;
  }

  final List<String> labels;

  /// True when this is the root name (`.`).
  bool get isRoot => labels.isEmpty;

  @override
  bool operator ==(Object other) =>
      other is DnsName && _stringsEqual(other.labels, labels);

  @override
  int get hashCode => Object.hashAll(labels);

  @override
  String toString() => labels.isEmpty ? '.' : labels.join('.');
}

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A DNS operation code: query plus future codes.
sealed class DnsOpcode {
  const DnsOpcode();

  factory DnsOpcode.fromBits(int bits) => switch (bits) {
        0 => const DnsOpcodeQuery(),
        _ => DnsOpcodeUnknown(bits),
      };

  int get toBits => switch (this) {
        DnsOpcodeQuery() => 0,
        DnsOpcodeUnknown(value: final v) => v & 0x0f,
      };

  @override
  bool operator ==(Object other);

  @override
  int get hashCode;
}

/// The standard query opcode (0).
final class DnsOpcodeQuery extends DnsOpcode {
  const DnsOpcodeQuery();

  @override
  bool operator ==(Object other) => other is DnsOpcodeQuery;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'DnsOpcode.query';
}

/// A future (unknown) opcode.
final class DnsOpcodeUnknown extends DnsOpcode {
  const DnsOpcodeUnknown(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is DnsOpcodeUnknown && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'DnsOpcode.unknown($value)';
}

/// A DNS response code: the six standardized codes plus future ones.
sealed class DnsResponseCode {
  const DnsResponseCode();

  factory DnsResponseCode.fromBits(int bits) => switch (bits) {
        0 => const DnsResponseCodeNoError(),
        1 => const DnsResponseCodeFormatError(),
        2 => const DnsResponseCodeServerFailure(),
        3 => const DnsResponseCodeNameError(),
        4 => const DnsResponseCodeNotImplemented(),
        5 => const DnsResponseCodeRefused(),
        _ => DnsResponseCodeUnknown(bits),
      };

  int get toBits => switch (this) {
        DnsResponseCodeNoError() => 0,
        DnsResponseCodeFormatError() => 1,
        DnsResponseCodeServerFailure() => 2,
        DnsResponseCodeNameError() => 3,
        DnsResponseCodeNotImplemented() => 4,
        DnsResponseCodeRefused() => 5,
        DnsResponseCodeUnknown(value: final v) => v & 0x0f,
      };

  @override
  bool operator ==(Object other);

  @override
  int get hashCode;
}

/// No error (0).
final class DnsResponseCodeNoError extends DnsResponseCode {
  const DnsResponseCodeNoError();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeNoError;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'DnsResponseCode.noError';
}

/// Format error (1).
final class DnsResponseCodeFormatError extends DnsResponseCode {
  const DnsResponseCodeFormatError();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeFormatError;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'DnsResponseCode.formatError';
}

/// Server failure (2).
final class DnsResponseCodeServerFailure extends DnsResponseCode {
  const DnsResponseCodeServerFailure();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeServerFailure;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'DnsResponseCode.serverFailure';
}

/// Name error (3).
final class DnsResponseCodeNameError extends DnsResponseCode {
  const DnsResponseCodeNameError();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeNameError;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'DnsResponseCode.nameError';
}

/// Not implemented (4).
final class DnsResponseCodeNotImplemented extends DnsResponseCode {
  const DnsResponseCodeNotImplemented();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeNotImplemented;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'DnsResponseCode.notImplemented';
}

/// Refused (5).
final class DnsResponseCodeRefused extends DnsResponseCode {
  const DnsResponseCodeRefused();

  @override
  bool operator ==(Object other) => other is DnsResponseCodeRefused;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'DnsResponseCode.refused';
}

/// A future (unknown) response code.
final class DnsResponseCodeUnknown extends DnsResponseCode {
  const DnsResponseCodeUnknown(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is DnsResponseCodeUnknown && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'DnsResponseCode.unknown($value)';
}

/// The header flag word as named protocol facts.
final class DnsFlags {
  const DnsFlags({
    required this.isResponse,
    required this.opcode,
    required this.authoritativeAnswer,
    required this.truncated,
    required this.recursionDesired,
    required this.recursionAvailable,
    required this.responseCode,
  });

  /// The standard query flags: recursion desired, no error.
  factory DnsFlags.query() => const DnsFlags(
        isResponse: false,
        opcode: DnsOpcodeQuery(),
        authoritativeAnswer: false,
        truncated: false,
        recursionDesired: true,
        recursionAvailable: false,
        responseCode: DnsResponseCodeNoError(),
      );

  final bool isResponse;
  final DnsOpcode opcode;
  final bool authoritativeAnswer;
  final bool truncated;
  final bool recursionDesired;
  final bool recursionAvailable;
  final DnsResponseCode responseCode;

  @override
  bool operator ==(Object other) =>
      other is DnsFlags &&
      other.isResponse == isResponse &&
      other.opcode == opcode &&
      other.authoritativeAnswer == authoritativeAnswer &&
      other.truncated == truncated &&
      other.recursionDesired == recursionDesired &&
      other.recursionAvailable == recursionAvailable &&
      other.responseCode == responseCode;

  @override
  int get hashCode => Object.hash(
        isResponse,
        opcode,
        authoritativeAnswer,
        truncated,
        recursionDesired,
        recursionAvailable,
        responseCode,
      );

  @override
  String toString() =>
      'DnsFlags(response: $isResponse, $opcode, rcode: $responseCode)';
}

/// The fixed 12-byte message header.
final class DnsHeader {
  const DnsHeader({
    required this.id,
    required this.flags,
    required this.questionCount,
    required this.answerCount,
    required this.authorityCount,
    required this.additionalCount,
  });

  final int id;
  final DnsFlags flags;
  final int questionCount;
  final int answerCount;
  final int authorityCount;
  final int additionalCount;

  @override
  bool operator ==(Object other) =>
      other is DnsHeader &&
      other.id == id &&
      other.flags == flags &&
      other.questionCount == questionCount &&
      other.answerCount == answerCount &&
      other.authorityCount == authorityCount &&
      other.additionalCount == additionalCount;

  @override
  int get hashCode => Object.hash(
        id,
        flags,
        questionCount,
        answerCount,
        authorityCount,
        additionalCount,
      );

  @override
  String toString() => 'DnsHeader(id: $id, $flags, '
      'qd: $questionCount an: $answerCount ns: $authorityCount '
      'ar: $additionalCount)';
}

/// A DNS resource record type: the nine known codes plus future ones.
sealed class DnsRecordType {
  const DnsRecordType();

  factory DnsRecordType.fromU16(int value) => switch (value) {
        1 => const DnsRecordTypeA(),
        2 => const DnsRecordTypeNS(),
        5 => const DnsRecordTypeCNAME(),
        6 => const DnsRecordTypeSOA(),
        12 => const DnsRecordTypePTR(),
        15 => const DnsRecordTypeMX(),
        16 => const DnsRecordTypeTXT(),
        28 => const DnsRecordTypeAAAA(),
        33 => const DnsRecordTypeSRV(),
        _ => DnsRecordTypeUnknown(value),
      };

  int get toU16 => switch (this) {
        DnsRecordTypeA() => 1,
        DnsRecordTypeNS() => 2,
        DnsRecordTypeCNAME() => 5,
        DnsRecordTypeSOA() => 6,
        DnsRecordTypePTR() => 12,
        DnsRecordTypeMX() => 15,
        DnsRecordTypeTXT() => 16,
        DnsRecordTypeAAAA() => 28,
        DnsRecordTypeSRV() => 33,
        DnsRecordTypeUnknown(value: final v) => v,
      };

  @override
  bool operator ==(Object other);

  @override
  int get hashCode;
}

/// Address record (1).
final class DnsRecordTypeA extends DnsRecordType {
  const DnsRecordTypeA();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeA;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'DnsRecordType.a';
}

/// Name-server record (2).
final class DnsRecordTypeNS extends DnsRecordType {
  const DnsRecordTypeNS();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeNS;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'DnsRecordType.ns';
}

/// Canonical-name record (5).
final class DnsRecordTypeCNAME extends DnsRecordType {
  const DnsRecordTypeCNAME();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeCNAME;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'DnsRecordType.cname';
}

/// Start-of-authority record (6).
final class DnsRecordTypeSOA extends DnsRecordType {
  const DnsRecordTypeSOA();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeSOA;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'DnsRecordType.soa';
}

/// Pointer record (12).
final class DnsRecordTypePTR extends DnsRecordType {
  const DnsRecordTypePTR();

  @override
  bool operator ==(Object other) => other is DnsRecordTypePTR;

  @override
  int get hashCode => 12;

  @override
  String toString() => 'DnsRecordType.ptr';
}

/// Mail-exchange record (15).
final class DnsRecordTypeMX extends DnsRecordType {
  const DnsRecordTypeMX();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeMX;

  @override
  int get hashCode => 15;

  @override
  String toString() => 'DnsRecordType.mx';
}

/// Text record (16).
final class DnsRecordTypeTXT extends DnsRecordType {
  const DnsRecordTypeTXT();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeTXT;

  @override
  int get hashCode => 16;

  @override
  String toString() => 'DnsRecordType.txt';
}

/// IPv6 address record (28).
final class DnsRecordTypeAAAA extends DnsRecordType {
  const DnsRecordTypeAAAA();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeAAAA;

  @override
  int get hashCode => 28;

  @override
  String toString() => 'DnsRecordType.aaaa';
}

/// Service record (33).
final class DnsRecordTypeSRV extends DnsRecordType {
  const DnsRecordTypeSRV();

  @override
  bool operator ==(Object other) => other is DnsRecordTypeSRV;

  @override
  int get hashCode => 33;

  @override
  String toString() => 'DnsRecordType.srv';
}

/// A future (unknown) record type.
final class DnsRecordTypeUnknown extends DnsRecordType {
  const DnsRecordTypeUnknown(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordTypeUnknown && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'DnsRecordType.unknown($value)';
}

/// A DNS class: internet plus future classes.
sealed class DnsClass {
  const DnsClass();

  factory DnsClass.fromU16(int value) => switch (value) {
        1 => const DnsClassIN(),
        _ => DnsClassUnknown(value),
      };

  int get toU16 => switch (this) {
        DnsClassIN() => 1,
        DnsClassUnknown(value: final v) => v,
      };

  @override
  bool operator ==(Object other);

  @override
  int get hashCode;
}

/// The internet class (1).
final class DnsClassIN extends DnsClass {
  const DnsClassIN();

  @override
  bool operator ==(Object other) => other is DnsClassIN;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'DnsClass.in';
}

/// A future (unknown) class.
final class DnsClassUnknown extends DnsClass {
  const DnsClassUnknown(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is DnsClassUnknown && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'DnsClass.unknown($value)';
}

/// A DNS question from the question section.
final class DnsQuestion {
  const DnsQuestion({
    required this.name,
    required this.qtype,
    required this.qclass,
  });

  final DnsName name;
  final DnsRecordType qtype;
  final DnsClass qclass;

  @override
  bool operator ==(Object other) =>
      other is DnsQuestion &&
      other.name == name &&
      other.qtype == qtype &&
      other.qclass == qclass;

  @override
  int get hashCode => Object.hash(name, qtype, qclass);

  @override
  String toString() => 'DnsQuestion($name, $qtype, $qclass)';
}

/// DNS SRV record data used by DNS-SD and mDNS service discovery.
final class DnsSrvRecord {
  const DnsSrvRecord({
    required this.priority,
    required this.weight,
    required this.port,
    required this.target,
  });

  final int priority;
  final int weight;
  final int port;
  final DnsName target;

  @override
  bool operator ==(Object other) =>
      other is DnsSrvRecord &&
      other.priority == priority &&
      other.weight == weight &&
      other.port == port &&
      other.target == target;

  @override
  int get hashCode => Object.hash(priority, weight, port, target);

  @override
  String toString() => 'DnsSrvRecord($priority, $weight, $port, $target)';
}

/// The interpreted payload of a DNS resource record.
sealed class DnsRecordData {
  const DnsRecordData();

  @override
  bool operator ==(Object other);

  @override
  int get hashCode;
}

/// An IPv4 address payload (exactly 4 bytes).
final class DnsRecordDataA extends DnsRecordData {
  const DnsRecordDataA._(this.address);

  /// Builds an A payload; throws [RangeError] unless [address] holds
  /// exactly 4 bytes in the 0-255 range.
  factory DnsRecordDataA(List<int> address) {
    if (address.length != 4) {
      throw RangeError('A record data must be 4 bytes');
    }
    _checkBytes(address);
    return DnsRecordDataA._(List.unmodifiable(address));
  }

  final List<int> address;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataA && _intsEqual(other.address, address);

  @override
  int get hashCode => Object.hashAll(address);

  @override
  String toString() => 'DnsRecordData.a(${address.join('.')})';
}

/// An IPv6 address payload (exactly 16 bytes).
final class DnsRecordDataAAAA extends DnsRecordData {
  const DnsRecordDataAAAA._(this.address);

  /// Builds an AAAA payload; throws [RangeError] unless [address]
  /// holds exactly 16 bytes in the 0-255 range.
  factory DnsRecordDataAAAA(List<int> address) {
    if (address.length != 16) {
      throw RangeError('AAAA record data must be 16 bytes');
    }
    _checkBytes(address);
    return DnsRecordDataAAAA._(List.unmodifiable(address));
  }

  final List<int> address;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataAAAA && _intsEqual(other.address, address);

  @override
  int get hashCode => Object.hashAll(address);

  @override
  String toString() => 'DnsRecordData.aaaa(${address.length} bytes)';
}

/// A canonical-name payload.
final class DnsRecordDataCNAME extends DnsRecordData {
  const DnsRecordDataCNAME(this.name);

  final DnsName name;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataCNAME && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'DnsRecordData.cname($name)';
}

/// A pointer payload.
final class DnsRecordDataPTR extends DnsRecordData {
  const DnsRecordDataPTR(this.name);

  final DnsName name;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataPTR && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'DnsRecordData.ptr($name)';
}

/// A service payload.
final class DnsRecordDataSRV extends DnsRecordData {
  const DnsRecordDataSRV(this.service);

  final DnsSrvRecord service;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataSRV && other.service == service;

  @override
  int get hashCode => service.hashCode;

  @override
  String toString() => 'DnsRecordData.srv($service)';
}

/// An uninterpreted payload for other record types.
final class DnsRecordDataRaw extends DnsRecordData {
  const DnsRecordDataRaw._(this.bytes);

  /// Builds a raw payload; throws [RangeError] unless every byte is
  /// in the 0-255 range.
  factory DnsRecordDataRaw(List<int> bytes) {
    _checkBytes(bytes);
    return DnsRecordDataRaw._(List.unmodifiable(bytes));
  }

  final List<int> bytes;

  @override
  bool operator ==(Object other) =>
      other is DnsRecordDataRaw && _intsEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hashAll(bytes);

  @override
  String toString() => 'DnsRecordData.raw(${bytes.length} bytes)';
}

bool _intsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

void _checkBytes(List<int> bytes) {
  for (final byte in bytes) {
    if (byte < 0 || byte > 255) {
      throw RangeError('byte $byte out of the 0-255 range');
    }
  }
}

/// A DNS resource record from answer, authority, or additional sections.
final class DnsResourceRecord {
  const DnsResourceRecord({
    required this.name,
    required this.rrtype,
    required this.rrclass,
    required this.ttl,
    required this.data,
  });

  final DnsName name;
  final DnsRecordType rrtype;
  final DnsClass rrclass;
  final int ttl;
  final DnsRecordData data;

  @override
  bool operator ==(Object other) =>
      other is DnsResourceRecord &&
      other.name == name &&
      other.rrtype == rrtype &&
      other.rrclass == rrclass &&
      other.ttl == ttl &&
      other.data == data;

  @override
  int get hashCode => Object.hash(name, rrtype, rrclass, ttl, data);

  @override
  String toString() => 'DnsResourceRecord($name, $rrtype, ttl: $ttl)';
}

/// A complete DNS message with all four RFC 1035 sections.
final class DnsMessage {
  const DnsMessage({
    required this.header,
    required this.questions,
    required this.answers,
    required this.authorities,
    required this.additionals,
  });

  final DnsHeader header;
  final List<DnsQuestion> questions;
  final List<DnsResourceRecord> answers;
  final List<DnsResourceRecord> authorities;
  final List<DnsResourceRecord> additionals;

  /// True when this is a successful response.
  bool isSuccess() =>
      header.flags.isResponse &&
      header.flags.responseCode == const DnsResponseCodeNoError();

  /// The first answer matching [qtype], or null.
  DnsResourceRecord? firstAnswerOfType(DnsRecordType qtype) {
    for (final record in answers) {
      if (record.rrtype == qtype) {
        return record;
      }
    }
    return null;
  }

  /// All IPv4 answers from the answer section.
  List<List<int>> ipv4Answers() => [
        for (final record in answers)
          if (record.data is DnsRecordDataA)
            (record.data as DnsRecordDataA).address,
      ];

  /// All IPv6 answers from the answer section.
  List<List<int>> ipv6Answers() => [
        for (final record in answers)
          if (record.data is DnsRecordDataAAAA)
            (record.data as DnsRecordDataAAAA).address,
      ];

  /// All PTR names from the answer section.
  List<DnsName> ptrAnswers() => [
        for (final record in answers)
          if (record.data is DnsRecordDataPTR)
            (record.data as DnsRecordDataPTR).name,
      ];

  /// All SRV records from answer and additional sections.
  List<DnsSrvRecord> serviceRecords() => [
        for (final record in [...answers, ...additionals])
          if (record.data is DnsRecordDataSRV)
            (record.data as DnsRecordDataSRV).service,
      ];

  @override
  bool operator ==(Object other) =>
      other is DnsMessage &&
      other.header == header &&
      _questionsEqual(other.questions, questions) &&
      _recordsEqual(other.answers, answers) &&
      _recordsEqual(other.authorities, authorities) &&
      _recordsEqual(other.additionals, additionals);

  @override
  int get hashCode => Object.hash(
        header,
        Object.hashAll(questions),
        Object.hashAll(answers),
        Object.hashAll(authorities),
        Object.hashAll(additionals),
      );

  @override
  String toString() => 'DnsMessage($header, '
      '${questions.length}q/${answers.length}a/'
      '${authorities.length}ns/${additionals.length}ar)';
}

bool _questionsEqual(List<DnsQuestion> a, List<DnsQuestion> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _recordsEqual(List<DnsResourceRecord> a, List<DnsResourceRecord> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Base of the 9-variant DNS failure vocabulary. [toString] mirrors
/// the Rust `Debug` text byte-for-byte, since the source defines no
/// `Display`; [debugName] is the variant name.
sealed class DnsError implements Exception {
  const DnsError();

  String get debugName;
}

/// Fewer than 12 header bytes arrived.
final class TruncatedHeader extends DnsError {
  const TruncatedHeader();

  @override
  String get debugName => 'TruncatedHeader';

  @override
  bool operator ==(Object other) => other is TruncatedHeader;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'TruncatedHeader';
}

/// A section ended mid-field.
final class UnexpectedEof extends DnsError {
  const UnexpectedEof();

  @override
  String get debugName => 'UnexpectedEof';

  @override
  bool operator ==(Object other) => other is UnexpectedEof;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'UnexpectedEof';
}

/// A label exceeded 63 bytes ([length] counts bytes).
final class LabelTooLong extends DnsError {
  const LabelTooLong({required this.length});

  final int length;

  @override
  String get debugName => 'LabelTooLong';

  @override
  bool operator ==(Object other) =>
      other is LabelTooLong && other.length == length;

  @override
  int get hashCode => length.hashCode;

  @override
  String toString() => 'LabelTooLong { length: $length }';
}

/// An encoded name exceeded 255 bytes.
final class NameTooLong extends DnsError {
  const NameTooLong();

  @override
  String get debugName => 'NameTooLong';

  @override
  bool operator ==(Object other) => other is NameTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'NameTooLong';
}

/// A compression pointer aimed past the input end.
final class PointerOutOfBounds extends DnsError {
  const PointerOutOfBounds({required this.offset});

  final int offset;

  @override
  String get debugName => 'PointerOutOfBounds';

  @override
  bool operator ==(Object other) =>
      other is PointerOutOfBounds && other.offset == offset;

  @override
  int get hashCode => offset.hashCode;

  @override
  String toString() => 'PointerOutOfBounds { offset: $offset }';
}

/// Pointers looped or chained past 128 hops.
final class PointerLoop extends DnsError {
  const PointerLoop();

  @override
  String get debugName => 'PointerLoop';

  @override
  bool operator ==(Object other) => other is PointerLoop;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'PointerLoop';
}

/// A label carried non-ASCII bytes.
final class NonAsciiLabel extends DnsError {
  const NonAsciiLabel();

  @override
  String get debugName => 'NonAsciiLabel';

  @override
  bool operator ==(Object other) => other is NonAsciiLabel;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'NonAsciiLabel';
}

/// A section held more entries than its u16 count.
final class InvalidSectionCount extends DnsError {
  const InvalidSectionCount();

  @override
  String get debugName => 'InvalidSectionCount';

  @override
  bool operator ==(Object other) => other is InvalidSectionCount;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'InvalidSectionCount';
}

/// A well-formed but unsupported shape, with the reason.
final class Unsupported extends DnsError {
  const Unsupported(this.reason);

  final String reason;

  @override
  String get debugName => 'Unsupported';

  @override
  bool operator ==(Object other) =>
      other is Unsupported && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;

  @override
  String toString() => 'Unsupported("$reason")';
}

/// Builds a standard recursive single-question DNS query.
///
/// Throws [RangeError] unless [id] fits the u16 range.
DnsMessage buildQuery(int id, DnsName name, DnsRecordType qtype) {
  if (id < 0 || id > 0xffff) {
    throw RangeError('query id $id out of the u16 range');
  }
  return DnsMessage(
    header: DnsHeader(
      id: id,
      flags: DnsFlags.query(),
      questionCount: 1,
      answerCount: 0,
      authorityCount: 0,
      additionalCount: 0,
    ),
    questions: [
      DnsQuestion(name: name, qtype: qtype, qclass: const DnsClassIN())
    ],
    answers: [],
    authorities: [],
    additionals: [],
  );
}

/// Parses raw DNS wire-format bytes into a structured message.
///
/// Trailing bytes past the four sections are ignored. Throws
/// [RangeError] unless every input byte is in the 0-255 range.
DnsMessage parseDnsMessage(List<int> input) {
  _checkBytes(input);
  if (input.length < _dnsHeaderLen) {
    throw const TruncatedHeader();
  }
  final cursor = _Cursor();
  final header = DnsHeader(
    id: _readU16(input, cursor),
    flags: _parseFlags(_readU16(input, cursor)),
    questionCount: _readU16(input, cursor),
    answerCount: _readU16(input, cursor),
    authorityCount: _readU16(input, cursor),
    additionalCount: _readU16(input, cursor),
  );
  final questions = _parseQuestions(input, cursor, header.questionCount);
  final answers = _parseRecords(input, cursor, header.answerCount);
  final authorities = _parseRecords(input, cursor, header.authorityCount);
  final additionals = _parseRecords(input, cursor, header.additionalCount);
  return DnsMessage(
    header: header,
    questions: questions,
    answers: answers,
    authorities: authorities,
    additionals: additionals,
  );
}

final class _Cursor {
  int offset = 0;
}

DnsFlags _parseFlags(int word) => DnsFlags(
      isResponse: word & 0x8000 != 0,
      opcode: DnsOpcode.fromBits((word >> 11) & 0x0f),
      authoritativeAnswer: word & 0x0400 != 0,
      truncated: word & 0x0200 != 0,
      recursionDesired: word & 0x0100 != 0,
      recursionAvailable: word & 0x0080 != 0,
      responseCode: DnsResponseCode.fromBits(word & 0x000f),
    );

List<DnsQuestion> _parseQuestions(List<int> input, _Cursor cursor, int count) {
  final questions = <DnsQuestion>[];
  for (var i = 0; i < count; i++) {
    final name = _readName(input, cursor);
    final qtype = DnsRecordType.fromU16(_readU16(input, cursor));
    final qclass = DnsClass.fromU16(_readU16(input, cursor));
    questions.add(DnsQuestion(name: name, qtype: qtype, qclass: qclass));
  }
  return questions;
}

List<DnsResourceRecord> _parseRecords(
    List<int> input, _Cursor cursor, int count) {
  final records = <DnsResourceRecord>[];
  for (var i = 0; i < count; i++) {
    final name = _readName(input, cursor);
    final rrtype = DnsRecordType.fromU16(_readU16(input, cursor));
    final rrclass = DnsClass.fromU16(_readU16(input, cursor));
    final ttl = _readU32(input, cursor);
    final rdlength = _readU16(input, cursor);
    if (input.length - cursor.offset < rdlength) {
      throw const UnexpectedEof();
    }
    final rdataStart = cursor.offset;
    final rdataEnd = rdataStart + rdlength;
    final DnsRecordData data;
    if (rrtype is DnsRecordTypeA) {
      if (rdlength != 4) {
        throw const Unsupported('A record data must be 4 bytes');
      }
      data = DnsRecordDataA(input.sublist(rdataStart, rdataEnd));
    } else if (rrtype is DnsRecordTypeAAAA) {
      if (rdlength != 16) {
        throw const Unsupported('AAAA record data must be 16 bytes');
      }
      data = DnsRecordDataAAAA(input.sublist(rdataStart, rdataEnd));
    } else if (rrtype is DnsRecordTypeCNAME) {
      data = DnsRecordDataCNAME(_readSingleRdataName(input, rdataStart,
          rdataEnd, 'CNAME record data must contain exactly one DNS name'));
    } else if (rrtype is DnsRecordTypePTR) {
      data = DnsRecordDataPTR(_readSingleRdataName(input, rdataStart, rdataEnd,
          'PTR record data must contain exactly one DNS name'));
    } else if (rrtype is DnsRecordTypeSRV) {
      if (rdlength < 7) {
        throw const Unsupported(
            'SRV record data must contain priority, weight, port, and target');
      }
      final dataCursor = _Cursor()..offset = rdataStart;
      final service = DnsSrvRecord(
        priority: _readU16(input, dataCursor),
        weight: _readU16(input, dataCursor),
        port: _readU16(input, dataCursor),
        target: _readName(input, dataCursor),
      );
      if (dataCursor.offset > rdataEnd) {
        throw const UnexpectedEof();
      }
      if (dataCursor.offset != rdataEnd) {
        throw const Unsupported(
            'SRV record data must contain exactly priority, weight, port, and target');
      }
      data = DnsRecordDataSRV(service);
    } else {
      data = DnsRecordDataRaw(input.sublist(rdataStart, rdataEnd));
    }
    cursor.offset = rdataEnd;
    records.add(DnsResourceRecord(
      name: name,
      rrtype: rrtype,
      rrclass: rrclass,
      ttl: ttl,
      data: data,
    ));
  }
  return records;
}

DnsName _readSingleRdataName(
    List<int> input, int rdataStart, int rdataEnd, String trailingError) {
  final dataCursor = _Cursor()..offset = rdataStart;
  final name = _readName(input, dataCursor);
  if (dataCursor.offset > rdataEnd) {
    throw const UnexpectedEof();
  }
  if (dataCursor.offset != rdataEnd) {
    throw Unsupported(trailingError);
  }
  return name;
}

DnsName _readName(List<int> input, _Cursor cursor) {
  final labels = <String>[];
  var offset = cursor.offset;
  int? consumedCursor;
  final visited = <int>{};
  var pointerHops = 0;
  var encodedLen = 1;

  while (true) {
    if (offset >= input.length) {
      throw const UnexpectedEof();
    }
    if (!visited.add(offset)) {
      throw const PointerLoop();
    }
    final len = input[offset];
    final prefix = len & 0xc0;
    if (prefix == 0x00) {
      offset += 1;
      if (len == 0) {
        cursor.offset = consumedCursor ?? offset;
        final name = DnsName(labels: labels);
        _validateEncodedNameLen(name);
        return name;
      }
      // Proof of dead arm: this branch only runs for prefix-00
      // length bytes, which top out at 63 by construction; the source
      // keeps this guard, so the lane mirrors it.
      if (len > _maxLabelLen) {
        throw LabelTooLong(length: len);
      }
      if (input.length - offset < len) {
        throw const UnexpectedEof();
      }
      final labelBytes = input.sublist(offset, offset + len);
      _validateLabel(labelBytes);
      encodedLen += 1 + len;
      if (encodedLen > _maxEncodedNameLen) {
        throw const NameTooLong();
      }
      try {
        labels.add(utf8.decode(labelBytes));
      } on FormatException {
        // Proof of dead arm: [_validateLabel] above proved every byte
        // is ASCII, which always decodes; the source keeps this guard,
        // so the lane mirrors it.
        throw const NonAsciiLabel();
      }
      offset += len;
    } else if (prefix == 0xc0) {
      if (input.length - offset < 2) {
        throw const UnexpectedEof();
      }
      consumedCursor ??= offset + 2;
      pointerHops += 1;
      if (pointerHops > _maxNamePointerHops) {
        throw const PointerLoop();
      }
      final pointer = ((len & 0x3f) << 8) | input[offset + 1];
      if (pointer >= input.length) {
        throw PointerOutOfBounds(offset: pointer);
      }
      offset = pointer;
    } else {
      throw const Unsupported('reserved DNS label prefix');
    }
  }
}

/// Serializes a structured message into uncompressed wire bytes.
///
/// Header counts are ignored: the section lengths are written. Throws
/// [RangeError] for out-of-range id, ttl, ports, unknown code
/// payloads, or address bytes that the Rust types would forbid.
List<int> serializeDnsMessage(DnsMessage message) {
  if (message.questions.length > 0xffff ||
      message.answers.length > 0xffff ||
      message.authorities.length > 0xffff ||
      message.additionals.length > 0xffff) {
    throw const InvalidSectionCount();
  }
  _checkU16(message.header.id, 'header id');
  final output = <int>[];
  _writeU16(output, message.header.id);
  _writeU16(output, _serializeFlags(message.header.flags));
  _writeU16(output, message.questions.length);
  _writeU16(output, message.answers.length);
  _writeU16(output, message.authorities.length);
  _writeU16(output, message.additionals.length);
  for (final question in message.questions) {
    _writeName(output, question.name);
    _writeU16(output, _checkedTypeCode(question.qtype));
    _writeU16(output, _checkedClassCode(question.qclass));
  }
  for (final record in message.answers) {
    _writeRecord(output, record);
  }
  for (final record in message.authorities) {
    _writeRecord(output, record);
  }
  for (final record in message.additionals) {
    _writeRecord(output, record);
  }
  return output;
}

int _serializeFlags(DnsFlags flags) {
  var word = 0;
  if (flags.isResponse) {
    word |= 0x8000;
  }
  word |= flags.opcode.toBits << 11;
  if (flags.authoritativeAnswer) {
    word |= 0x0400;
  }
  if (flags.truncated) {
    word |= 0x0200;
  }
  if (flags.recursionDesired) {
    word |= 0x0100;
  }
  if (flags.recursionAvailable) {
    word |= 0x0080;
  }
  return word | flags.responseCode.toBits;
}

void _writeName(List<int> output, DnsName name) {
  _validateEncodedNameLen(name);
  for (final label in name.labels) {
    final bytes = utf8.encode(label);
    _validateLabel(bytes);
    output.add(bytes.length);
    output.addAll(bytes);
  }
  output.add(0);
}

void _writeRecord(List<int> output, DnsResourceRecord record) {
  _writeName(output, record.name);
  _writeU16(output, _checkedTypeCode(record.rrtype));
  _writeU16(output, _checkedClassCode(record.rrclass));
  _checkU32(record.ttl, 'record ttl');
  _writeU32(output, record.ttl);
  final data = <int>[];
  final payload = record.data;
  if (payload is DnsRecordDataA) {
    data.addAll(payload.address);
  } else if (payload is DnsRecordDataAAAA) {
    data.addAll(payload.address);
  } else if (payload is DnsRecordDataCNAME) {
    _writeName(data, payload.name);
  } else if (payload is DnsRecordDataPTR) {
    _writeName(data, payload.name);
  } else if (payload is DnsRecordDataSRV) {
    _checkU16(payload.service.priority, 'SRV priority');
    _checkU16(payload.service.weight, 'SRV weight');
    _checkU16(payload.service.port, 'SRV port');
    _writeU16(data, payload.service.priority);
    _writeU16(data, payload.service.weight);
    _writeU16(data, payload.service.port);
    _writeName(data, payload.service.target);
  } else if (payload is DnsRecordDataRaw) {
    data.addAll(payload.bytes);
  }
  if (data.length > 0xffff) {
    throw const Unsupported('record data too large');
  }
  _writeU16(output, data.length);
  output.addAll(data);
}

int _checkedTypeCode(DnsRecordType type) {
  final code = type.toU16;
  if (code < 0 || code > 0xffff) {
    throw RangeError('record type $code out of the u16 range');
  }
  return code;
}

int _checkedClassCode(DnsClass klass) {
  final code = klass.toU16;
  if (code < 0 || code > 0xffff) {
    throw RangeError('class $code out of the u16 range');
  }
  return code;
}

void _checkU16(int value, String what) {
  if (value < 0 || value > 0xffff) {
    throw RangeError('$what $value out of the u16 range');
  }
}

void _checkU32(int value, String what) {
  if (value < 0 || value > 0xffffffff) {
    throw RangeError('$what $value out of the u32 range');
  }
}

void _validateLabel(List<int> label) {
  if (label.length > _maxLabelLen) {
    throw LabelTooLong(length: label.length);
  }
  if (label.any((byte) => byte > 0x7f)) {
    throw const NonAsciiLabel();
  }
}

void _validateEncodedNameLen(DnsName name) {
  var len = 1;
  for (final label in name.labels) {
    final labelLen = utf8.encode(label).length;
    if (labelLen > _maxLabelLen) {
      throw LabelTooLong(length: labelLen);
    }
    len += 1 + labelLen;
  }
  if (len > _maxEncodedNameLen) {
    throw const NameTooLong();
  }
}

int _readU16(List<int> input, _Cursor cursor) {
  if (input.length - cursor.offset < 2) {
    throw const UnexpectedEof();
  }
  final value = (input[cursor.offset] << 8) | input[cursor.offset + 1];
  cursor.offset += 2;
  return value;
}

int _readU32(List<int> input, _Cursor cursor) {
  if (input.length - cursor.offset < 4) {
    throw const UnexpectedEof();
  }
  final value = (input[cursor.offset] << 24) |
      (input[cursor.offset + 1] << 16) |
      (input[cursor.offset + 2] << 8) |
      input[cursor.offset + 3];
  cursor.offset += 4;
  return value;
}

void _writeU16(List<int> output, int value) {
  output
    ..add((value >> 8) & 0xff)
    ..add(value & 0xff);
}

void _writeU32(List<int> output, int value) {
  output
    ..add((value >> 24) & 0xff)
    ..add((value >> 16) & 0xff)
    ..add((value >> 8) & 0xff)
    ..add(value & 0xff);
}
