/// Strict bounded IPP/1.1 printer status framing.
///
/// Transcribed from the Rust `ipp-protocol` crate: the same request
/// encoding, the same response gates in the same order, and the same
/// 12-variant error vocabulary with byte-exact messages.
library;

import 'dart:collection';
import 'dart:convert';

/// Crate version this lane mirrors.
const String ippVersion = '0.1.0';

/// The Get-Printer-Attributes operation id.
const int getPrinterAttributesOperation = 0x000b;

/// The successful-ok response status.
const int successfulOkStatus = 0x0000;

/// The maximum message size in bytes (64 KiB).
const int maxMessageBytes = 64 * 1024;

/// The maximum text/name/keyword length in bytes.
const int maxTextBytes = 255;

/// The maximum state-reason values per response.
const int maxStateReasons = 32;

/// The 9 attributes a response may carry, in request order.
const List<String> requestedAttributes = [
  'printer-name',
  'printer-info',
  'printer-location',
  'printer-make-and-model',
  'printer-state',
  'printer-state-reasons',
  'printer-is-accepting-jobs',
  'queued-job-count',
  'printer-up-time',
];

const int _operationAttributesTag = 0x01;
const int _printerAttributesTag = 0x04;
const int _endOfAttributesTag = 0x03;
const int _integerTag = 0x21;
const int _booleanTag = 0x22;
const int _enumTag = 0x23;
const int _textWithoutLanguageTag = 0x41;
const int _nameWithoutLanguageTag = 0x42;
const int _keywordTag = 0x44;
const int _uriTag = 0x45;
const int _charsetTag = 0x47;
const int _naturalLanguageTag = 0x48;

/// Base of the 12-variant IPP failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class IppProtocolError implements Exception {
  const IppProtocolError();

  String get debugName;
}

/// An input failed request-side validation, with the reason.
final class Validation extends IppProtocolError {
  const Validation(this.message);

  final String message;

  @override
  String get debugName => 'Validation';

  @override
  bool operator ==(Object other) =>
      other is Validation && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'invalid IPP input: $message';
}

/// A length-prefixed field ran past the buffer end.
final class Truncated extends IppProtocolError {
  const Truncated();

  @override
  String get debugName => 'Truncated';

  @override
  bool operator ==(Object other) => other is Truncated;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'truncated IPP message';
}

/// The message exceeded the 64 KiB ceiling.
final class MessageTooLarge extends IppProtocolError {
  const MessageTooLarge({required this.limit});

  final int limit;

  @override
  String get debugName => 'MessageTooLarge';

  @override
  bool operator ==(Object other) =>
      other is MessageTooLarge && other.limit == limit;

  @override
  int get hashCode => limit.hashCode;

  @override
  String toString() => 'IPP message exceeds $limit bytes';
}

/// The version was not IPP/1.1.
final class UnsupportedVersion extends IppProtocolError {
  const UnsupportedVersion({required this.major, required this.minor});

  final int major;
  final int minor;

  @override
  String get debugName => 'UnsupportedVersion';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedVersion &&
      other.major == major &&
      other.minor == minor;

  @override
  int get hashCode => Object.hash(major, minor);

  @override
  String toString() => 'unsupported IPP version $major.$minor';
}

/// The response carried a non-ok status.
final class Status extends IppProtocolError {
  const Status(this.status);

  final int status;

  @override
  String get debugName => 'Status';

  @override
  bool operator ==(Object other) => other is Status && other.status == status;

  @override
  int get hashCode => status.hashCode;

  @override
  String toString() =>
      'IPP response returned status 0x${status.toRadixString(16).padLeft(4, '0')}';
}

/// The response request id did not match the request.
final class RequestIdMismatch extends IppProtocolError {
  const RequestIdMismatch({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'RequestIdMismatch';

  @override
  bool operator ==(Object other) =>
      other is RequestIdMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'IPP response request id $actual does not match $expected';
}

/// A group or value tag appeared out of order.
final class UnexpectedGroup extends IppProtocolError {
  const UnexpectedGroup(this.tag);

  final int tag;

  @override
  String get debugName => 'UnexpectedGroup';

  @override
  bool operator ==(Object other) =>
      other is UnexpectedGroup && other.tag == tag;

  @override
  int get hashCode => tag.hashCode;

  @override
  String toString() =>
      'unexpected IPP group tag 0x${tag.toRadixString(16).padLeft(2, '0')}';
}

/// An attribute fell outside the known vocabulary.
final class UnexpectedAttribute extends IppProtocolError {
  const UnexpectedAttribute(this.attribute);

  final String attribute;

  @override
  String get debugName => 'UnexpectedAttribute';

  @override
  bool operator ==(Object other) =>
      other is UnexpectedAttribute && other.attribute == attribute;

  @override
  int get hashCode => attribute.hashCode;

  @override
  String toString() => 'unexpected IPP attribute `$attribute`';
}

/// An attribute value failed its syntax rule, with the expectation.
final class InvalidValue extends IppProtocolError {
  const InvalidValue({required this.attribute, required this.expected});

  final String attribute;
  final String expected;

  @override
  String get debugName => 'InvalidValue';

  @override
  bool operator ==(Object other) =>
      other is InvalidValue &&
      other.attribute == attribute &&
      other.expected == expected;

  @override
  int get hashCode => Object.hash(attribute, expected);

  @override
  String toString() => 'IPP attribute `$attribute` must be $expected';
}

/// A named attribute repeated (or a multi-value cardinality broke).
final class DuplicateAttribute extends IppProtocolError {
  const DuplicateAttribute(this.attribute);

  final String attribute;

  @override
  String get debugName => 'DuplicateAttribute';

  @override
  bool operator ==(Object other) =>
      other is DuplicateAttribute && other.attribute == attribute;

  @override
  int get hashCode => attribute.hashCode;

  @override
  String toString() => 'duplicate IPP attribute `$attribute`';
}

/// A required attribute never appeared.
final class MissingAttribute extends IppProtocolError {
  const MissingAttribute(this.attribute);

  final String attribute;

  @override
  String get debugName => 'MissingAttribute';

  @override
  bool operator ==(Object other) =>
      other is MissingAttribute && other.attribute == attribute;

  @override
  int get hashCode => attribute.hashCode;

  @override
  String toString() => 'IPP response is missing `$attribute`';
}

/// Bytes remained after the end-of-attributes tag.
final class TrailingData extends IppProtocolError {
  const TrailingData();

  @override
  String get debugName => 'TrailingData';

  @override
  bool operator ==(Object other) => other is TrailingData;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'IPP response contains trailing data';
}

/// A printer state: the three standardized codes plus future ones.
sealed class PrinterState {
  const PrinterState();

  factory PrinterState.fromCode(int code) => switch (code) {
        3 => const PrinterStateIdle(),
        4 => const PrinterStateProcessing(),
        5 => const PrinterStateStopped(),
        _ => PrinterStateUnknown(code),
      };

  String get asString => switch (this) {
        PrinterStateIdle() => 'idle',
        PrinterStateProcessing() => 'processing',
        PrinterStateStopped() => 'stopped',
        PrinterStateUnknown() => 'unknown',
      };

  int get code => switch (this) {
        PrinterStateIdle() => 3,
        PrinterStateProcessing() => 4,
        PrinterStateStopped() => 5,
        // Proof of dead arm: [PrinterStateUnknown] overrides [code]
        // with its field, so this switch never sees an unknown
        // instance; the arm keeps the switch exhaustive.
        PrinterStateUnknown(code: final c) => c,
      };
}

/// The printer is idle (code 3).
final class PrinterStateIdle extends PrinterState {
  const PrinterStateIdle();

  @override
  bool operator ==(Object other) => other is PrinterStateIdle;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'PrinterState.idle';
}

/// The printer is processing (code 4).
final class PrinterStateProcessing extends PrinterState {
  const PrinterStateProcessing();

  @override
  bool operator ==(Object other) => other is PrinterStateProcessing;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'PrinterState.processing';
}

/// The printer is stopped (code 5).
final class PrinterStateStopped extends PrinterState {
  const PrinterStateStopped();

  @override
  bool operator ==(Object other) => other is PrinterStateStopped;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'PrinterState.stopped';
}

/// A future (unknown) printer-state code.
final class PrinterStateUnknown extends PrinterState {
  const PrinterStateUnknown(this.code);

  @override
  final int code;

  @override
  bool operator ==(Object other) =>
      other is PrinterStateUnknown && other.code == code;

  @override
  int get hashCode => code.hashCode;

  @override
  String toString() => 'PrinterState.unknown($code)';
}

/// The nine decoded printer attributes.
final class PrinterAttributes {
  const PrinterAttributes({
    required this.printerName,
    required this.printerInfo,
    required this.printerLocation,
    required this.printerMakeAndModel,
    required this.printerState,
    required this.printerStateReasons,
    required this.printerIsAcceptingJobs,
    required this.queuedJobCount,
    required this.printerUpTimeSeconds,
  });

  final String printerName;
  final String? printerInfo;
  final String? printerLocation;
  final String printerMakeAndModel;
  final PrinterState printerState;
  final List<String> printerStateReasons;
  final bool printerIsAcceptingJobs;
  final int queuedJobCount;
  final int printerUpTimeSeconds;

  @override
  bool operator ==(Object other) =>
      other is PrinterAttributes &&
      other.printerName == printerName &&
      other.printerInfo == printerInfo &&
      other.printerLocation == printerLocation &&
      other.printerMakeAndModel == printerMakeAndModel &&
      other.printerState == printerState &&
      _stringsEqual(other.printerStateReasons, printerStateReasons) &&
      other.printerIsAcceptingJobs == printerIsAcceptingJobs &&
      other.queuedJobCount == queuedJobCount &&
      other.printerUpTimeSeconds == printerUpTimeSeconds;

  @override
  int get hashCode => Object.hash(
        printerName,
        printerInfo,
        printerLocation,
        printerMakeAndModel,
        printerState,
        Object.hashAll(printerStateReasons),
        printerIsAcceptingJobs,
        queuedJobCount,
        printerUpTimeSeconds,
      );

  @override
  String toString() =>
      'PrinterAttributes($printerName, $printerState, $queuedJobCount queued)';
}

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Renders the Get-Printer-Attributes request frame for [printerUri].
///
/// Throws [Validation] when [requestId] is zero or out of the u32
/// range, or the URI is not a bounded printable `ipp://` URI.
List<int> encodeGetPrinterAttributes(int requestId, String printerUri) {
  if (requestId < 0 || requestId > 0xffffffff) {
    throw const Validation('request id must be a 32-bit value');
  }
  if (requestId == 0) {
    throw const Validation('request id must be non-zero');
  }
  _validateUri(printerUri);
  final out = <int>[
    1,
    1,
    (getPrinterAttributesOperation >> 8) & 0xff,
    getPrinterAttributesOperation & 0xff,
    (requestId >> 24) & 0xff,
    (requestId >> 16) & 0xff,
    (requestId >> 8) & 0xff,
    requestId & 0xff,
    _operationAttributesTag,
  ];
  _pushAttribute(out, _charsetTag, 'attributes-charset', utf8.encode('utf-8'));
  _pushAttribute(
    out,
    _naturalLanguageTag,
    'attributes-natural-language',
    utf8.encode('en-us'),
  );
  _pushAttribute(out, _uriTag, 'printer-uri', utf8.encode(printerUri));
  for (var index = 0; index < requestedAttributes.length; index++) {
    _pushAttribute(
      out,
      _keywordTag,
      index == 0 ? 'requested-attributes' : '',
      utf8.encode(requestedAttributes[index]),
    );
  }
  out.add(_endOfAttributesTag);
  // Proof of dead arm: the longest encodable frame (a 1024-byte URI)
  // is about 1.4 KiB, far below the 64 KiB ceiling; the source keeps
  // this guard, so the lane mirrors it.
  if (out.length > maxMessageBytes) {
    throw const MessageTooLarge(limit: maxMessageBytes);
  }
  return out;
}

void _validateUri(String uri) {
  final byteLength = utf8.encode(uri).length;
  final units = uri.codeUnits;
  if (byteLength < 7 ||
      byteLength > 1024 ||
      !uri.startsWith('ipp://') ||
      units.any((unit) => unit > 0x7f) ||
      units.any((unit) => unit <= 0x20 || unit == 0x7f)) {
    throw const Validation('printer URI must be a bounded printable ipp URI');
  }
}

void _pushAttribute(List<int> out, int tag, String name, List<int> value) {
  final nameBytes = utf8.encode(name);
  // Proof of dead arm: request-side names are fixed literals and the
  // URI value is capped at 1024 bytes, so neither length can exceed
  // the u16 range; the source keeps these guards, so the lane does.
  if (nameBytes.length > 0xffff) {
    throw const Validation('attribute name exceeds IPP length');
  }
  if (value.length > 0xffff) {
    throw const Validation('attribute value exceeds IPP length');
  }
  out
    ..add(tag)
    ..add((nameBytes.length >> 8) & 0xff)
    ..add(nameBytes.length & 0xff)
    ..addAll(nameBytes)
    ..add((value.length >> 8) & 0xff)
    ..add(value.length & 0xff)
    ..addAll(value);
}

/// Decodes the Get-Printer-Attributes response [bytes].
///
/// Throws the matching [IppProtocolError] variant when the header,
/// group order, attribute vocabulary, value syntaxes, or trailing
/// data check out wrong.
PrinterAttributes decodeGetPrinterAttributesResponse(
  List<int> bytes,
  int expectedRequestId,
) {
  if (bytes.length > maxMessageBytes) {
    throw const MessageTooLarge(limit: maxMessageBytes);
  }
  final cursor = _Cursor(bytes);
  final major = cursor.byte();
  final minor = cursor.byte();
  if (major != 1 || minor != 1) {
    throw UnsupportedVersion(major: major, minor: minor);
  }
  final status = cursor.u16();
  if (status != successfulOkStatus) {
    throw Status(status);
  }
  final actualRequestId = cursor.u32();
  if (actualRequestId != expectedRequestId) {
    throw RequestIdMismatch(
      expected: expectedRequestId,
      actual: actualRequestId,
    );
  }

  final operation = SplayTreeMap<String, List<_TaggedValue>>();
  final printer = SplayTreeMap<String, List<_TaggedValue>>();
  int? group;
  var seenOperation = false;
  var seenPrinter = false;
  String? previousName;
  var ended = false;
  while (!cursor.isEmpty) {
    final tag = cursor.byte();
    if (tag == _operationAttributesTag || tag == _printerAttributesTag) {
      final valid = tag == _operationAttributesTag
          ? !seenOperation && !seenPrinter
          : seenOperation && !seenPrinter;
      if (ended || !valid) {
        throw UnexpectedGroup(tag);
      }
      seenOperation = seenOperation || tag == _operationAttributesTag;
      seenPrinter = seenPrinter || tag == _printerAttributesTag;
      group = tag;
      previousName = null;
    } else if (tag == _endOfAttributesTag) {
      ended = true;
      if (!cursor.isEmpty) {
        throw const TrailingData();
      }
      break;
    } else if (tag >= 0x10) {
      final currentGroup = group;
      if (currentGroup == null) {
        throw UnexpectedGroup(tag);
      }
      // Proof of dead arm: the end-of-attributes branch always breaks,
      // so [ended] is never set when a value tag is read; the source
      // keeps this guard, so the lane mirrors it.
      if (ended) {
        throw const TrailingData();
      }
      final nameLength = cursor.u16();
      final String name;
      if (nameLength == 0) {
        final previous = previousName;
        if (previous == null) {
          throw const InvalidValue(
            attribute: '<additional-value>',
            expected: 'preceded by a named attribute',
          );
        }
        name = previous;
      } else {
        name = _parseName(cursor.take(nameLength));
        previousName = name;
      }
      final valueLength = cursor.u16();
      final value = cursor.take(valueLength);
      final SplayTreeMap<String, List<_TaggedValue>> target;
      if (currentGroup == _operationAttributesTag) {
        target = operation;
      } else if (currentGroup == _printerAttributesTag) {
        target = printer;
      } else {
        // Proof of dead arm: [group] only ever holds one of the two
        // group tags; the source keeps this guard, so the lane does.
        throw UnexpectedGroup(currentGroup);
      }
      if (nameLength != 0 && target.containsKey(name)) {
        throw DuplicateAttribute(name);
      }
      target.putIfAbsent(name, () => []).add(_TaggedValue(tag, value));
    } else {
      throw UnexpectedGroup(tag);
    }
  }
  if (!ended) {
    throw const Truncated();
  }
  _validateOperationAttributes(operation);
  _validateKnownPrinterAttributes(printer);

  return PrinterAttributes(
    printerName: _requiredText(
      printer,
      'printer-name',
      _nameWithoutLanguageTag,
    ),
    printerInfo: _optionalText(
      printer,
      'printer-info',
      _textWithoutLanguageTag,
    ),
    printerLocation: _optionalText(
      printer,
      'printer-location',
      _textWithoutLanguageTag,
    ),
    printerMakeAndModel: _requiredText(
      printer,
      'printer-make-and-model',
      _textWithoutLanguageTag,
    ),
    printerState: _requiredPrinterState(printer),
    printerStateReasons: _requiredKeywords(printer, 'printer-state-reasons'),
    printerIsAcceptingJobs: _requiredBoolean(
      printer,
      'printer-is-accepting-jobs',
    ),
    queuedJobCount: _requiredNonnegativeInteger(printer, 'queued-job-count'),
    printerUpTimeSeconds: _requiredNonnegativeInteger(
      printer,
      'printer-up-time',
    ),
  );
}

/// One raw value: its syntax tag plus the unconsumed value bytes.
final class _TaggedValue {
  const _TaggedValue(this.tag, this.bytes);

  final int tag;
  final List<int> bytes;
}

final class _Cursor {
  _Cursor(this.bytes);

  final List<int> bytes;
  int offset = 0;

  bool get isEmpty => offset == bytes.length;

  int byte() => take(1)[0];

  int u16() {
    final raw = take(2);
    return (raw[0] << 8) | raw[1];
  }

  int u32() {
    final raw = take(4);
    return (raw[0] << 24) | (raw[1] << 16) | (raw[2] << 8) | raw[3];
  }

  List<int> take(int length) {
    final end = offset + length;
    if (end > bytes.length) {
      throw const Truncated();
    }
    final out = bytes.sublist(offset, end);
    offset = end;
    return out;
  }
}

String _parseName(List<int> raw) {
  if (raw.isEmpty ||
      raw.length > maxTextBytes ||
      raw.any((byte) => byte > 0x7f) ||
      raw.any((byte) => byte <= 0x20 || byte == 0x7f)) {
    throw const InvalidValue(
      attribute: '<attribute-name>',
      expected: 'bounded printable ASCII',
    );
  }
  try {
    return utf8.decode(raw);
  } on FormatException {
    // Proof of dead arm: the ASCII guard above accepts only bytes
    // below 0x80, which always decode; the source keeps this guard,
    // so the lane mirrors it.
    throw const InvalidValue(attribute: '<attribute-name>', expected: 'ASCII');
  }
}

void _validateOperationAttributes(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
) {
  for (final name in attributes.keys) {
    if (name != 'attributes-charset' &&
        name != 'attributes-natural-language' &&
        name != 'status-message' &&
        name != 'detailed-status-message') {
      throw UnexpectedAttribute(name);
    }
  }
  final charset = _requiredText(attributes, 'attributes-charset', _charsetTag);
  if (!_equalsIgnoreAsciiCase(charset, 'utf-8')) {
    throw const InvalidValue(
      attribute: 'attributes-charset',
      expected: 'utf-8',
    );
  }
  final language = _requiredText(
    attributes,
    'attributes-natural-language',
    _naturalLanguageTag,
  );
  final languageBytes = utf8.encode(language);
  if (languageBytes.length > 35 ||
      languageBytes.any((byte) => byte > 0x7f) ||
      languageBytes.any(
        (byte) => !((byte >= 0x30 && byte <= 0x39) ||
            (byte >= 0x41 && byte <= 0x5a) ||
            (byte >= 0x61 && byte <= 0x7a) ||
            byte == 0x2d),
      )) {
    throw const InvalidValue(
      attribute: 'attributes-natural-language',
      expected: 'a bounded language tag',
    );
  }
  for (final name in ['status-message', 'detailed-status-message']) {
    if (attributes.containsKey(name)) {
      _optionalText(attributes, name, _textWithoutLanguageTag);
    }
  }
}

bool _equalsIgnoreAsciiCase(String a, String b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    var x = a.codeUnitAt(i);
    var y = b.codeUnitAt(i);
    if (x >= 0x41 && x <= 0x5a) {
      x += 0x20;
    }
    // Proof of dead arm: the only call site passes the lowercase
    // literal 'utf-8' as [b], so the [y] fold never fires; the helper
    // stays general to mirror `eq_ignore_ascii_case`.
    if (y >= 0x41 && y <= 0x5a) {
      y += 0x20;
    }
    if (x != y) {
      return false;
    }
  }
  return true;
}

void _validateKnownPrinterAttributes(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
) {
  for (final name in attributes.keys) {
    if (!requestedAttributes.contains(name)) {
      throw UnexpectedAttribute(name);
    }
  }
}

String _requiredText(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
  int expectedTag,
) {
  final value = _optionalText(attributes, name, expectedTag);
  if (value == null) {
    throw MissingAttribute(name);
  }
  return value;
}

String? _optionalText(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
  int expectedTag,
) {
  final values = attributes[name];
  if (values == null) {
    return null;
  }
  final value = _single(values, name);
  if (value.tag != expectedTag) {
    throw InvalidValue(
      attribute: name,
      expected: 'the standardized string syntax',
    );
  }
  if (value.bytes.isEmpty ||
      value.bytes.length > maxTextBytes ||
      value.bytes.any((byte) => byte <= 0x1f || byte == 0x7f)) {
    throw InvalidValue(
      attribute: name,
      expected: 'non-empty bounded UTF-8 text without control characters',
    );
  }
  try {
    return utf8.decode(value.bytes);
  } on FormatException {
    throw InvalidValue(attribute: name, expected: 'UTF-8 text');
  }
}

int _requiredI32(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
  int expectedTag,
) {
  final values = attributes[name];
  if (values == null) {
    throw MissingAttribute(name);
  }
  final value = _single(values, name);
  if (value.tag != expectedTag || value.bytes.length != 4) {
    throw InvalidValue(attribute: name, expected: 'one four-byte integer');
  }
  final raw = value.bytes;
  final unsigned = (raw[0] << 24) | (raw[1] << 16) | (raw[2] << 8) | raw[3];
  return unsigned >= 0x80000000 ? unsigned - 0x100000000 : unsigned;
}

int _requiredNonnegativeInteger(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
) {
  final value = _requiredI32(attributes, name, _integerTag);
  if (value < 0) {
    throw InvalidValue(attribute: name, expected: 'a non-negative integer');
  }
  return value;
}

PrinterState _requiredPrinterState(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
) {
  final code = _requiredI32(attributes, 'printer-state', _enumTag);
  if (code < 3) {
    throw const InvalidValue(
      attribute: 'printer-state',
      expected: 'a standardized or future positive printer-state enum',
    );
  }
  return PrinterState.fromCode(code);
}

bool _requiredBoolean(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
) {
  final values = attributes[name];
  if (values == null) {
    throw MissingAttribute(name);
  }
  final value = _single(values, name);
  if (value.tag != _booleanTag ||
      value.bytes.length != 1 ||
      value.bytes[0] > 1) {
    throw InvalidValue(
      attribute: name,
      expected: 'one canonical boolean octet',
    );
  }
  return value.bytes[0] == 1;
}

List<String> _requiredKeywords(
  SplayTreeMap<String, List<_TaggedValue>> attributes,
  String name,
) {
  final values = attributes[name];
  if (values == null) {
    throw MissingAttribute(name);
  }
  if (values.isEmpty || values.length > maxStateReasons) {
    throw InvalidValue(attribute: name, expected: '1..=32 keyword values');
  }
  final output = <String>[];
  for (final value in values) {
    if (value.tag != _keywordTag ||
        value.bytes.isEmpty ||
        value.bytes.length > maxTextBytes ||
        value.bytes.any((byte) => byte > 0x7f) ||
        value.bytes.any(
          (byte) => byte <= 0x1f || byte == 0x7f || byte == 0x20,
        )) {
      throw InvalidValue(
        attribute: name,
        expected: 'bounded printable ASCII keywords',
      );
    }
    try {
      output.add(utf8.decode(value.bytes));
    } on FormatException {
      // Proof of dead arm: the ASCII guard above accepts only bytes
      // below 0x80, which always decode; the source keeps this
      // guard, so the lane mirrors it.
      throw InvalidValue(attribute: name, expected: 'ASCII keywords');
    }
  }
  final sorted = output.toList()..sort();
  final deduped = <String>[];
  for (final reason in sorted) {
    if (deduped.isEmpty || deduped.last != reason) {
      deduped.add(reason);
    }
  }
  if (deduped.length != values.length) {
    throw DuplicateAttribute(name);
  }
  return deduped;
}

_TaggedValue _single(List<_TaggedValue> values, String name) {
  if (values.length != 1) {
    throw DuplicateAttribute(name);
  }
  return values[0];
}
