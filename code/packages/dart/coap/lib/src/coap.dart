/// Strict bounded CoAP GET request and response framing.
///
/// Transcribed from the Rust `coap-protocol` crate: the same confirmable
/// GET encoding, the same option/code/correlation gates in the same
/// order, and the same 18-variant error vocabulary with byte-exact
/// messages.
library;

import 'dart:convert';

/// Crate version this lane mirrors.
const String version = '0.1.0';

/// The only CoAP version this runtime speaks.
const int coapVersion = 1;

/// Largest accepted token, in bytes.
const int maxTokenBytes = 8;

/// Largest accepted URI path segment count.
const int maxPathSegments = 16;

/// Largest accepted URI path payload, in bytes.
const int maxPathBytes = 512;

/// Largest accepted datagram, in bytes.
const int maxDatagramBytes = 8 * 1024;

/// Content-Format number for `text/plain`.
const int contentFormatTextPlain = 0;

/// Content-Format number for `application/json`.
const int contentFormatApplicationJson = 50;

const int _codeEmpty = 0;
const int _codeGet = 1;
const int _optionEtag = 4;
const int _optionObserve = 6;
const int _optionLocationPath = 8;
const int _optionUriPath = 11;
const int _optionContentFormat = 12;
const int _optionMaxAge = 14;
const int _optionAccept = 17;
const int _optionLocationQuery = 20;
const int _optionBlock2 = 23;
const int _optionSize2 = 28;

/// CoAP message type (2-bit wire field).
enum MessageType {
  confirmable,
  nonConfirmable,
  acknowledgement,
  reset;

  int get wire => switch (this) {
        MessageType.confirmable => 0,
        MessageType.nonConfirmable => 1,
        MessageType.acknowledgement => 2,
        MessageType.reset => 3,
      };

  static MessageType fromWire(int value) => switch (value) {
        0 => MessageType.confirmable,
        1 => MessageType.nonConfirmable,
        2 => MessageType.acknowledgement,
        _ => MessageType.reset,
      };
}

/// CoAP response code: 3-bit class plus 5-bit detail.
final class ResponseCode {
  const ResponseCode({required this.class_, required this.detail});

  /// 2.05 Content.
  static const ResponseCode content = ResponseCode(class_: 2, detail: 5);

  final int class_;
  final int detail;

  bool get isSuccess => class_ == 2;

  int get wire => (class_ << 5) | detail;

  @override
  bool operator ==(Object other) =>
      other is ResponseCode && other.class_ == class_ && other.detail == detail;

  @override
  int get hashCode => Object.hash(class_, detail);

  @override
  String toString() => '${class_}.${detail.toString().padLeft(2, '0')}';
}

bool _listEquals(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _stringListEquals(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// The Rust `u8`/`u16`/`Vec<u8>` bounds surface as [RangeError] in Dart:
/// out-of-range ints are caller bugs (Rust cannot express them), so they
/// fail loud at the boundary instead of wrapping silently.
void _checkByte(int value, String name) {
  if (value < 0 || value > 0xff) {
    throw RangeError.range(value, 0, 0xff, name);
  }
}

void _checkU16(int value, String name) {
  if (value < 0 || value > 0xffff) {
    throw RangeError.range(value, 0, 0xffff, name);
  }
}

/// The request side of one exchange: message id plus token.
final class RequestContext {
  const RequestContext._({required this.messageId, required this.token});

  /// Binds [messageId] to [token], rejecting empty and over-long tokens.
  /// The token is copied: later caller mutation cannot corrupt the context.
  factory RequestContext.create(int messageId, List<int> token) {
    _checkU16(messageId, 'messageId');
    for (final byte in token) {
      _checkByte(byte, 'token');
    }
    if (token.isEmpty || token.length > maxTokenBytes) {
      throw InvalidTokenLength(token.length);
    }
    return RequestContext._(
      messageId: messageId,
      token: List<int>.unmodifiable(List<int>.of(token)),
    );
  }

  /// Builds a context without validating the token length, mirroring the
  /// Rust struct literal: [encodeConfirmableGet] re-checks the length and
  /// reports [InvalidTokenLength] for out-of-range tokens. Integer bounds
  /// are still enforced (they are type errors, not protocol errors).
  factory RequestContext.unchecked(int messageId, List<int> token) {
    _checkU16(messageId, 'messageId');
    for (final byte in token) {
      _checkByte(byte, 'token');
    }
    return RequestContext._(
      messageId: messageId,
      token: List<int>.unmodifiable(List<int>.of(token)),
    );
  }

  final int messageId;
  final List<int> token;

  @override
  bool operator ==(Object other) =>
      other is RequestContext &&
      other.messageId == messageId &&
      _listEquals(other.token, token);

  @override
  int get hashCode => Object.hash(messageId, Object.hashAll(token));

  @override
  String toString() => 'RequestContext(mid=$messageId, token=${token.length}B)';
}

/// One outbound CoAP GET: validated path plus optional Accept.
final class GetRequest {
  const GetRequest._({required this.pathSegments, required this.accept});

  /// Validates [path]: absolute, no query or fragment, 1–16 non-empty
  /// segments, control-free, at most 255 bytes per segment and 512 total.
  /// Lengths are UTF-8 byte lengths, like the Rust `str::len` checks.
  factory GetRequest.create(String path) {
    if (!path.startsWith('/') || path.contains('?') || path.contains('#')) {
      throw const InvalidPath(
        'path must begin with `/` and contain no query or fragment',
      );
    }
    final segments = path.substring(1).split('/');
    // `split` never yields an empty list (mirroring the Rust guard, which
    // is likewise unreachable but kept for fidelity).
    if (segments.isEmpty ||
        segments.length > maxPathSegments ||
        segments.any((segment) => segment.isEmpty)) {
      throw InvalidPath(
        'path must contain between 1 and $maxPathSegments non-empty segments',
      );
    }
    var totalBytes = 0;
    for (final segment in segments) {
      final bytes = _utf8Bytes(segment);
      totalBytes += bytes;
      if (bytes > 0xff || _hasControl(segment)) {
        throw InvalidPath(
          'path segments must be control-free, at most 255 bytes each, '
          'and at most $maxPathBytes bytes total',
        );
      }
    }
    if (totalBytes > maxPathBytes) {
      throw InvalidPath(
        'path segments must be control-free, at most 255 bytes each, '
        'and at most $maxPathBytes bytes total',
      );
    }
    return GetRequest._(
      pathSegments: List<String>.unmodifiable(segments),
      accept: null,
    );
  }

  final List<String> pathSegments;
  final int? accept;

  /// Returns this request with the Accept option set to [contentFormat].
  GetRequest withAccept(int contentFormat) {
    _checkU16(contentFormat, 'contentFormat');
    return GetRequest._(pathSegments: pathSegments, accept: contentFormat);
  }

  /// Re-renders the absolute path (`/seg1/seg2`).
  String get path => '/${pathSegments.join('/')}';

  @override
  bool operator ==(Object other) =>
      other is GetRequest &&
      other.accept == accept &&
      _stringListEquals(other.pathSegments, pathSegments);

  @override
  int get hashCode => Object.hash(Object.hashAll(pathSegments), accept);

  @override
  String toString() =>
      'GetRequest($path${accept == null ? '' : ', accept=$accept'})';
}

/// UTF-8 byte length of [value]. Dart strings can hold lone surrogates
/// (unrepresentable in Rust `&str`); the encoder reports them as U+FFFD,
/// so measure through it — malformed input fails closed downstream.
int _utf8Bytes(String value) => utf8.encode(value).length;

/// Mirrors Rust `char::is_control` (Unicode property Cc: U+0000–U+001F
/// and U+007F–U+009F).
bool _hasControl(String value) {
  for (final rune in value.runes) {
    if (rune <= 0x1f || (rune >= 0x7f && rune <= 0x9f)) return true;
  }
  return false;
}

/// One decoded CoAP response with its correlation and content fields.
final class CoapResponse {
  const CoapResponse({
    required this.messageType,
    required this.messageId,
    required this.code,
    required this.contentFormat,
    required this.payload,
  });

  final MessageType messageType;
  final int messageId;
  final ResponseCode code;
  final int? contentFormat;
  final List<int> payload;

  @override
  bool operator ==(Object other) =>
      other is CoapResponse &&
      other.messageType == messageType &&
      other.messageId == messageId &&
      other.code == code &&
      other.contentFormat == contentFormat &&
      _listEquals(other.payload, payload);

  @override
  int get hashCode => Object.hash(
        messageType,
        messageId,
        code,
        contentFormat,
        Object.hashAll(payload),
      );

  @override
  String toString() => 'CoapResponse($code, mid=$messageId)';
}

/// The two decode outcomes: a bare acknowledgement or a full response.
sealed class DecodedResponse {
  const DecodedResponse();
}

final class EmptyAcknowledgement extends DecodedResponse {
  const EmptyAcknowledgement({required this.messageId});

  final int messageId;

  @override
  bool operator ==(Object other) =>
      other is EmptyAcknowledgement && other.messageId == messageId;

  @override
  int get hashCode => messageId.hashCode;

  @override
  String toString() => 'EmptyAcknowledgement(mid=$messageId)';
}

final class Response extends DecodedResponse {
  const Response(this.response);

  final CoapResponse response;

  @override
  bool operator ==(Object other) =>
      other is Response && other.response == response;

  @override
  int get hashCode => response.hashCode;

  @override
  String toString() => 'Response($response)';
}

/// Base of the 18-variant CoAP failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class CoapError implements Exception {
  const CoapError();

  String get debugName;
}

/// A token fell outside the 1–8 byte range.
final class InvalidTokenLength extends CoapError {
  const InvalidTokenLength(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidTokenLength';

  @override
  bool operator ==(Object other) =>
      other is InvalidTokenLength && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'CoAP token length must be between 1 and $maxTokenBytes, got $actual';
}

/// A URI path failed shape validation, with the reason inline.
final class InvalidPath extends CoapError {
  const InvalidPath(this.message);

  final String message;

  @override
  String get debugName => 'InvalidPath';

  @override
  bool operator ==(Object other) =>
      other is InvalidPath && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'invalid CoAP URI path: $message';
}

/// Fewer than 4 bytes arrived.
final class DatagramTooShort extends CoapError {
  const DatagramTooShort(this.actual);

  final int actual;

  @override
  String get debugName => 'DatagramTooShort';

  @override
  bool operator ==(Object other) =>
      other is DatagramTooShort && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'CoAP datagram is too short: $actual bytes';
}

/// More than 8192 bytes arrived (or were produced).
final class DatagramTooLarge extends CoapError {
  const DatagramTooLarge({required this.actual, required this.maximum});

  final int actual;
  final int maximum;

  @override
  String get debugName => 'DatagramTooLarge';

  @override
  bool operator ==(Object other) =>
      other is DatagramTooLarge &&
      other.actual == actual &&
      other.maximum == maximum;

  @override
  int get hashCode => Object.hash(actual, maximum);

  @override
  String toString() =>
      'CoAP datagram is $actual bytes, exceeding the $maximum-byte limit';
}

/// The version nibble was not 1.
final class UnsupportedVersion extends CoapError {
  const UnsupportedVersion(this.actual);

  final int actual;

  @override
  String get debugName => 'UnsupportedVersion';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedVersion && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'CoAP version must be $coapVersion, got $actual';
}

/// The code byte fell outside classes 2, 4, and 5.
final class InvalidCode extends CoapError {
  const InvalidCode(this.code);

  final int code;

  @override
  String get debugName => 'InvalidCode';

  @override
  bool operator ==(Object other) => other is InvalidCode && other.code == code;

  @override
  int get hashCode => code.hashCode;

  @override
  String toString() =>
      'invalid CoAP response code 0x${code.toRadixString(16).padLeft(2, '0')}';
}

/// A code-zero message was not a bare 4-byte ACK.
final class InvalidEmptyMessage extends CoapError {
  const InvalidEmptyMessage();

  @override
  String get debugName => 'InvalidEmptyMessage';

  @override
  bool operator ==(Object other) => other is InvalidEmptyMessage;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'malformed empty CoAP message';
}

/// An option delta/length nibble was the reserved 15.
final class InvalidOptionNibble extends CoapError {
  const InvalidOptionNibble();

  @override
  String get debugName => 'InvalidOptionNibble';

  @override
  bool operator ==(Object other) => other is InvalidOptionNibble;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'CoAP option uses reserved nibble 15';
}

/// An option ran past the datagram end.
final class TruncatedOption extends CoapError {
  const TruncatedOption();

  @override
  String get debugName => 'TruncatedOption';

  @override
  bool operator ==(Object other) => other is TruncatedOption;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'truncated CoAP option';
}

/// An option number or component exceeded its encoding range.
final class OptionNumberOverflow extends CoapError {
  const OptionNumberOverflow();

  @override
  String get debugName => 'OptionNumberOverflow';

  @override
  bool operator ==(Object other) => other is OptionNumberOverflow;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'CoAP option number overflow';
}

/// A Content-Format value was over-long, zero-padded, or over u16.
final class NonCanonicalOptionValue extends CoapError {
  const NonCanonicalOptionValue({required this.option});

  final int option;

  @override
  String get debugName => 'NonCanonicalOptionValue';

  @override
  bool operator ==(Object other) =>
      other is NonCanonicalOptionValue && other.option == option;

  @override
  int get hashCode => option.hashCode;

  @override
  String toString() =>
      'CoAP option $option uses a non-canonical unsigned value';
}

/// Content-Format appeared twice.
final class DuplicateContentFormat extends CoapError {
  const DuplicateContentFormat();

  @override
  String get debugName => 'DuplicateContentFormat';

  @override
  bool operator ==(Object other) => other is DuplicateContentFormat;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'CoAP response repeats Content-Format';
}

/// An Observe (6) or Block2 (23) option arrived; both are out of scope.
final class UnsupportedOption extends CoapError {
  const UnsupportedOption(this.option);

  final int option;

  @override
  String get debugName => 'UnsupportedOption';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedOption && other.option == option;

  @override
  int get hashCode => option.hashCode;

  @override
  String toString() => 'CoAP option $option is outside this bounded runtime';
}

/// An unknown odd-numbered (critical) option arrived.
final class UnknownCriticalOption extends CoapError {
  const UnknownCriticalOption(this.option);

  final int option;

  @override
  String get debugName => 'UnknownCriticalOption';

  @override
  bool operator ==(Object other) =>
      other is UnknownCriticalOption && other.option == option;

  @override
  int get hashCode => option.hashCode;

  @override
  String toString() => 'unknown critical CoAP option $option';
}

/// A 0xFF marker closed the datagram with no payload behind it.
final class PayloadMarkerWithoutPayload extends CoapError {
  const PayloadMarkerWithoutPayload();

  @override
  String get debugName => 'PayloadMarkerWithoutPayload';

  @override
  bool operator ==(Object other) => other is PayloadMarkerWithoutPayload;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'CoAP payload marker is not followed by a payload';
}

/// The response token differed from the request token.
final class TokenMismatch extends CoapError {
  const TokenMismatch();

  @override
  String get debugName => 'TokenMismatch';

  @override
  bool operator ==(Object other) => other is TokenMismatch;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'CoAP response token mismatch';
}

/// An acknowledgement carried the wrong message id.
final class MessageIdMismatch extends CoapError {
  const MessageIdMismatch({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'MessageIdMismatch';

  @override
  bool operator ==(Object other) =>
      other is MessageIdMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'CoAP acknowledgement message id mismatch: expected $expected, got $actual';
}

/// The peer answered Reset.
final class ResetResponse extends CoapError {
  const ResetResponse();

  @override
  String get debugName => 'ResetResponse';

  @override
  bool operator ==(Object other) => other is ResetResponse;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'CoAP peer reset the exchange';
}

/// Renders one confirmable GET for [context] and [request].
List<int> encodeConfirmableGet(RequestContext context, GetRequest request) {
  if (context.token.isEmpty || context.token.length > maxTokenBytes) {
    throw InvalidTokenLength(context.token.length);
  }
  final bytes = <int>[
    (coapVersion << 6) |
        (MessageType.confirmable.wire << 4) |
        context.token.length,
    _codeGet,
    (context.messageId >> 8) & 0xff,
    context.messageId & 0xff,
    ...context.token,
  ];
  var previous = 0;
  for (final segment in request.pathSegments) {
    previous =
        _encodeOption(bytes, previous, _optionUriPath, utf8.encode(segment));
  }
  final accept = request.accept;
  if (accept != null) {
    previous =
        _encodeOption(bytes, previous, _optionAccept, _encodeUint(accept));
  }
  // Unreachable: the largest valid request is ~4.2KB (16×255-byte
  // segments plus a 2-byte Accept), far below the gate — same in Rust.
  if (bytes.length > maxDatagramBytes) {
    throw DatagramTooLarge(actual: bytes.length, maximum: maxDatagramBytes);
  }
  return bytes;
}

/// Renders the 4-byte acknowledgement for [messageId].
List<int> encodeEmptyAck(int messageId) {
  _checkU16(messageId, 'messageId');
  return [
    (coapVersion << 6) | (MessageType.acknowledgement.wire << 4),
    _codeEmpty,
    (messageId >> 8) & 0xff,
    messageId & 0xff,
  ];
}

/// Decodes one response, correlating it against [context].
DecodedResponse decodeResponse(List<int> bytes, RequestContext context) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  if (bytes.length < 4) throw DatagramTooShort(bytes.length);
  if (bytes.length > maxDatagramBytes) {
    throw DatagramTooLarge(actual: bytes.length, maximum: maxDatagramBytes);
  }
  final version = bytes[0] >> 6;
  if (version != coapVersion) throw UnsupportedVersion(version);
  final messageType = MessageType.fromWire((bytes[0] >> 4) & 0x03);
  if (messageType == MessageType.reset) throw const ResetResponse();
  final tokenLength = bytes[0] & 0x0f;
  if (tokenLength > maxTokenBytes || bytes.length < 4 + tokenLength) {
    throw InvalidTokenLength(tokenLength);
  }
  final code = bytes[1];
  final messageId = (bytes[2] << 8) | bytes[3];

  if (code == _codeEmpty) {
    if (messageType != MessageType.acknowledgement ||
        tokenLength != 0 ||
        bytes.length != 4) {
      throw const InvalidEmptyMessage();
    }
    if (messageId != context.messageId) {
      throw MessageIdMismatch(expected: context.messageId, actual: messageId);
    }
    return EmptyAcknowledgement(messageId: messageId);
  }

  final responseCode = ResponseCode(class_: code >> 5, detail: code & 0x1f);
  if (responseCode.class_ != 2 &&
      responseCode.class_ != 4 &&
      responseCode.class_ != 5) {
    throw InvalidCode(code);
  }
  if (!_listEquals(bytes.sublist(4, 4 + tokenLength), context.token)) {
    throw const TokenMismatch();
  }
  if (messageType == MessageType.acknowledgement &&
      messageId != context.messageId) {
    throw MessageIdMismatch(expected: context.messageId, actual: messageId);
  }

  final parsed = _decodeOptionsAndPayload(bytes, 4 + tokenLength);
  return Response(CoapResponse(
    messageType: messageType,
    messageId: messageId,
    code: responseCode,
    contentFormat: parsed.$1,
    payload: parsed.$2,
  ));
}

/// Decodes the option run starting at [cursor], returning the
/// Content-Format (if any) and the payload.
(int?, List<int>) _decodeOptionsAndPayload(List<int> bytes, int cursor) {
  var optionNumber = 0;
  int? contentFormat;
  while (cursor < bytes.length) {
    if (bytes[cursor] == 0xff) {
      cursor += 1;
      if (cursor == bytes.length) throw const PayloadMarkerWithoutPayload();
      return (contentFormat, bytes.sublist(cursor));
    }
    final header = bytes[cursor];
    cursor += 1;
    final delta = _decodeOptionComponent(header >> 4, bytes, cursor);
    cursor = delta.$2;
    final length = _decodeOptionComponent(header & 0x0f, bytes, cursor);
    cursor = length.$2;
    optionNumber += delta.$1;
    if (optionNumber > 0xffffffff) throw const OptionNumberOverflow();
    // Both addends are bounded (cursor ≤ 8192, length ≤ 65804 + slack),
    // so the sum cannot overflow a 64-bit int; only the length check is
    // live, mirroring the Rust `checked_add(...).filter(...)`.
    final end = cursor + length.$1;
    if (end > bytes.length) throw const TruncatedOption();
    final value = bytes.sublist(cursor, end);
    cursor = end;

    switch (optionNumber) {
      case _optionContentFormat:
        if (contentFormat != null) throw const DuplicateContentFormat();
        contentFormat = _decodeContentFormat(value);
      case _optionObserve || _optionBlock2:
        throw UnsupportedOption(optionNumber);
      case _optionEtag ||
            _optionLocationPath ||
            _optionMaxAge ||
            _optionLocationQuery ||
            _optionSize2:
        break;
      default:
        if (optionNumber.isOdd) throw UnknownCriticalOption(optionNumber);
    }
  }
  return (contentFormat, <int>[]);
}

/// Decodes a Content-Format value, enforcing canonical minimal encoding
/// and the u16 range. Lengths past 2 with no leading zero necessarily
/// exceed 0xFFFF (the leading-zero and over-8 cases fail just above),
/// which is exactly the Rust `u16::try_from` rejection — checked before
/// folding so no 64-bit wraparound can sneak a huge value through.
int _decodeContentFormat(List<int> value) {
  if (value.length > 8 || (value.length > 1 && value[0] == 0)) {
    throw const NonCanonicalOptionValue(option: _optionContentFormat);
  }
  if (value.length > 2) {
    throw const NonCanonicalOptionValue(option: _optionContentFormat);
  }
  var parsed = 0;
  for (final byte in value) {
    parsed = (parsed << 8) | byte;
  }
  return parsed;
}

/// Appends one option, returning the new previous option number.
int _encodeOption(List<int> bytes, int previous, int number, List<int> value) {
  // Encoded numbers always ascend (11s then 17), so the subtraction
  // cannot underflow; the check mirrors the Rust `checked_sub`.
  if (number < previous) throw const OptionNumberOverflow();
  final delta = _encodeOptionComponent(number - previous);
  final length = _encodeOptionComponent(value.length);
  bytes.add((delta.$1 << 4) | length.$1);
  bytes.addAll(delta.$2);
  bytes.addAll(length.$2);
  bytes.addAll(value);
  return number;
}

/// Encodes one delta/length component as (nibble, extension bytes).
/// The nibble-14 arm and the overflow below it are unreachable: encoded
/// deltas peak at 17 and lengths at 255, both served by nibble 13 —
/// kept to mirror the total Rust function.
(int, List<int>) _encodeOptionComponent(int value) {
  if (value <= 12) return (value, <int>[]);
  if (value <= 268) return (13, [value - 13]);
  if (value <= 65804) {
    final adjusted = value - 269;
    return (14, [(adjusted >> 8) & 0xff, adjusted & 0xff]);
  }
  throw const OptionNumberOverflow();
}

/// Decodes one delta/length component, returning (value, new cursor).
(int, int) _decodeOptionComponent(int nibble, List<int> bytes, int cursor) {
  if (nibble <= 12) return (nibble, cursor);
  if (nibble == 13) {
    if (cursor >= bytes.length) throw const TruncatedOption();
    return (bytes[cursor] + 13, cursor + 1);
  }
  if (nibble == 14) {
    if (cursor + 2 > bytes.length) throw const TruncatedOption();
    final extension = (bytes[cursor] << 8) | bytes[cursor + 1];
    return (extension + 269, cursor + 2);
  }
  throw const InvalidOptionNibble();
}

/// Minimal big-endian encoding of [value]. Callers guarantee 0–0xFFFF
/// ([withAccept] enforces the u16 bound), so the loop is total and the
/// output matches Rust byte-for-byte.
List<int> _encodeUint(int value) {
  if (value == 0) return <int>[];
  var remaining = value;
  final bytes = <int>[];
  while (remaining != 0) {
    bytes.add(remaining & 0xff);
    remaining = remaining >> 8;
  }
  return bytes.reversed.toList();
}
