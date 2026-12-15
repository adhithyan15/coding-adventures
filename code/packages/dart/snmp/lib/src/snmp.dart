/// Strict bounded SNMPv2c GET request and response framing.
///
/// Transcribed from the Rust `snmp-protocol` crate: the same BER
/// encoding, the same correlation and value gates in the same order,
/// and the same 24-variant error vocabulary with byte-exact messages.
///
/// One representability note: [Counter64] holds a [BigInt] because Dart
/// `int` is 64-bit signed and cannot hold the full u64 range the
/// source supports (the reference suite requires `u64::MAX`).
library;

import 'dart:convert';

/// Crate version this lane mirrors.
const String snmpVersion = '0.1.0';

/// The SNMPv2c version number on the wire.
const int snmpV2cVersion = 1;

/// The maximum community string size in bytes.
const int maxCommunityBytes = 128;

/// The maximum OIDs per GET request.
const int maxOids = 32;

/// The maximum arcs per OID.
const int maxOidArcs = 128;

/// The maximum OID text size in bytes.
const int maxOidTextBytes = 512;

/// The maximum datagram size in bytes.
const int maxDatagramBytes = 1472;

/// The maximum decoded value size in bytes.
const int maxValueBytes = 1024;

const int _tagInteger = 0x02;
const int _tagOctetString = 0x04;
const int _tagNull = 0x05;
const int _tagObjectIdentifier = 0x06;
const int _tagSequence = 0x30;
const int _tagIpAddress = 0x40;
const int _tagCounter32 = 0x41;
const int _tagGauge32 = 0x42;
const int _tagTimeTicks = 0x43;
const int _tagCounter64 = 0x46;
const int _tagGetRequest = 0xa0;
const int _tagGetResponse = 0xa2;
const int _tagNoSuchObject = 0x80;
const int _tagNoSuchInstance = 0x81;
const int _tagEndOfMibView = 0x82;

const int _u32Max = 0xffffffff;
const int _i32Max = 0x7fffffff;
const int _i32Min = -0x80000000;
final BigInt _u64Max = BigInt.parse('18446744073709551615');

void _checkByte(int value, String name) {
  if (value < 0 || value > 0xff) {
    throw RangeError.range(value, 0, 0xff, name);
  }
}

void _checkU32(int value, String name) {
  if (value < 0 || value > _u32Max) {
    throw RangeError.range(value, 0, _u32Max, name);
  }
}

void _checkI32(int value, String name) {
  if (value < _i32Min || value > _i32Max) {
    throw RangeError.range(value, _i32Min, _i32Max, name);
  }
}

bool _listEquals(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A validated object identifier: 2–128 arcs with the first-arc rules.
final class ObjectIdentifier {
  factory ObjectIdentifier(List<int> arcs) {
    for (final arc in arcs) {
      _checkU32(arc, 'arcs');
    }
    _validateOidArcs(arcs);
    return ObjectIdentifier._(List<int>.of(arcs));
  }

  factory ObjectIdentifier.parse(String value) {
    // Byte length, like Rust `str::len` (not UTF-16 length).
    if (value.isEmpty || utf8.encode(value).length > maxOidTextBytes) {
      throw const InvalidOid('OID text must be non-empty and bounded');
    }
    // Strips ONE leading dot, like `strip_prefix('.')`.
    final stripped = value.startsWith('.') ? value.substring(1) : value;
    if (stripped.isEmpty) {
      throw const InvalidOid('OID contains no arcs');
    }
    final arcs = <int>[];
    for (final arc in stripped.split('.')) {
      // UTF-16 length agrees with Rust byte length here: starting with
      // '0' while longer than one unit is the same predicate either way
      // (a leading '0' plus any second unit is long in both measures).
      if (arc.isEmpty || (arc.length > 1 && arc.startsWith('0'))) {
        throw const InvalidOid(
          'OID arcs must use canonical decimal notation',
        );
      }
      final parsed = int.tryParse(arc);
      if (parsed == null || parsed < 0 || parsed > _u32Max) {
        throw const InvalidOid('OID arc is not a 32-bit unsigned integer');
      }
      arcs.add(parsed);
    }
    return ObjectIdentifier(arcs);
  }

  const ObjectIdentifier._(this._arcs);

  final List<int> _arcs;

  /// The arcs as an unmodifiable view (mirrors the borrowed slice).
  List<int> get arcs => List<int>.unmodifiable(_arcs);

  @override
  bool operator ==(Object other) =>
      other is ObjectIdentifier && _listEquals(other._arcs, _arcs);

  @override
  int get hashCode => Object.hashAll(_arcs);

  @override
  String toString() => _arcs.join('.');
}

/// A GET request: positive request id plus 1–32 OIDs.
///
/// [GetRequest.create] validates like `GetRequest::new`.
/// [GetRequest.unchecked] mirrors the Rust public struct fields for
/// pre-validated values (integer bounds still enforced, domain checks
/// skipped — [encodeGetRequest] and [decodeGetResponse] re-validate).
final class GetRequest {
  GetRequest.unchecked({
    required int requestId,
    required this.oids,
  }) : requestId = requestId {
    _checkI32(requestId, 'requestId');
  }

  factory GetRequest.create(int requestId, List<ObjectIdentifier> oids) {
    _checkI32(requestId, 'requestId');
    final request = GetRequest.unchecked(requestId: requestId, oids: oids);
    _validateRequest(request);
    return request;
  }

  final int requestId;
  final List<ObjectIdentifier> oids;

  @override
  bool operator ==(Object other) =>
      other is GetRequest &&
      other.requestId == requestId &&
      other.oids.length == oids.length &&
      [for (var i = 0; i < oids.length; i++) other.oids[i] == oids[i]]
          .every((equal) => equal);

  @override
  int get hashCode => Object.hash(requestId, Object.hashAll(oids));

  @override
  String toString() => 'GetRequest($requestId, $oids)';
}

void _validateRequest(GetRequest request) {
  if (request.requestId <= 0) {
    throw InvalidRequestId(request.requestId);
  }
  if (request.oids.isEmpty || request.oids.length > maxOids) {
    throw InvalidOidCount(request.oids.length);
  }
  for (final oid in request.oids) {
    _validateOidArcs(oid._arcs);
  }
}

/// One decoded variable-binding value (8 variants).
sealed class SnmpValue {
  const SnmpValue();
}

/// A signed 64-bit integer.
final class SnmpInteger extends SnmpValue {
  const SnmpInteger(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is SnmpInteger && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpInteger($value)';
}

/// A raw byte string.
final class SnmpOctetString extends SnmpValue {
  const SnmpOctetString(this.value);

  final List<int> value;

  @override
  bool operator ==(Object other) =>
      other is SnmpOctetString && _listEquals(other.value, value);

  @override
  int get hashCode => Object.hashAll(value);

  @override
  String toString() => 'SnmpOctetString($value)';
}

/// An object identifier value.
final class SnmpObjectIdentifier extends SnmpValue {
  const SnmpObjectIdentifier(this.value);

  final ObjectIdentifier value;

  @override
  bool operator ==(Object other) =>
      other is SnmpObjectIdentifier && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpObjectIdentifier($value)';
}

/// Four IPv4 octets.
final class SnmpIpAddress extends SnmpValue {
  const SnmpIpAddress(this.value);

  final List<int> value;

  @override
  bool operator ==(Object other) =>
      other is SnmpIpAddress && _listEquals(other.value, value);

  @override
  int get hashCode => Object.hashAll(value);

  @override
  String toString() => 'SnmpIpAddress($value)';
}

/// An unsigned 32-bit counter.
final class SnmpCounter32 extends SnmpValue {
  const SnmpCounter32(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is SnmpCounter32 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpCounter32($value)';
}

/// An unsigned 32-bit gauge.
final class SnmpGauge32 extends SnmpValue {
  const SnmpGauge32(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is SnmpGauge32 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpGauge32($value)';
}

/// An unsigned 32-bit time-ticks count.
final class SnmpTimeTicks extends SnmpValue {
  const SnmpTimeTicks(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is SnmpTimeTicks && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpTimeTicks($value)';
}

/// An unsigned 64-bit counter as [BigInt] (Dart `int` cannot hold the
/// full u64 range).
final class SnmpCounter64 extends SnmpValue {
  SnmpCounter64(this.value);

  final BigInt value;

  @override
  bool operator ==(Object other) =>
      other is SnmpCounter64 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SnmpCounter64($value)';
}

/// One OID plus its decoded value.
final class VariableBinding {
  const VariableBinding({required this.oid, required this.value});

  final ObjectIdentifier oid;
  final SnmpValue value;

  @override
  bool operator ==(Object other) =>
      other is VariableBinding && other.oid == oid && other.value == value;

  @override
  int get hashCode => Object.hash(oid, value);

  @override
  String toString() => 'VariableBinding($oid, $value)';
}

/// A decoded GET response: request id plus correlated bindings.
final class GetResponse {
  const GetResponse({
    required this.requestId,
    required this.variableBindings,
  });

  final int requestId;
  final List<VariableBinding> variableBindings;

  @override
  bool operator ==(Object other) =>
      other is GetResponse &&
      other.requestId == requestId &&
      other.variableBindings.length == variableBindings.length &&
      [
        for (var i = 0; i < variableBindings.length; i++)
          other.variableBindings[i] == variableBindings[i]
      ].every((equal) => equal);

  @override
  int get hashCode => Object.hash(requestId, Object.hashAll(variableBindings));

  @override
  String toString() => 'GetResponse($requestId, $variableBindings)';
}

String _hex2(int byte) => byte.toRadixString(16).padLeft(2, '0');

/// Base of the 24-variant SNMP failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class SnmpError implements Exception {
  const SnmpError();

  String get debugName;
}

/// The community was empty or above 128 bytes.
final class InvalidCommunityLength extends SnmpError {
  const InvalidCommunityLength(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidCommunityLength';

  @override
  bool operator ==(Object other) =>
      other is InvalidCommunityLength && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'SNMP community must contain between 1 and $maxCommunityBytes bytes, got $actual';
}

/// The request id was not positive.
final class InvalidRequestId extends SnmpError {
  const InvalidRequestId(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidRequestId';

  @override
  bool operator ==(Object other) =>
      other is InvalidRequestId && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'SNMP request id must be positive, got $actual';
}

/// The OID count was 0 or above 32.
final class InvalidOidCount extends SnmpError {
  const InvalidOidCount(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidOidCount';

  @override
  bool operator ==(Object other) =>
      other is InvalidOidCount && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'SNMP GET must contain between 1 and $maxOids OIDs, got $actual';
}

/// An OID failed text, arc, or BER validation, with the reason.
final class InvalidOid extends SnmpError {
  const InvalidOid(this.message);

  final String message;

  @override
  String get debugName => 'InvalidOid';

  @override
  bool operator ==(Object other) =>
      other is InvalidOid && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'invalid SNMP OID: $message';
}

/// More than 1472 bytes arrived (or were produced).
final class DatagramTooLarge extends SnmpError {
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
      'SNMP datagram is $actual bytes, exceeding the $maximum-byte limit';
}

/// A tag, length, or value ran past the buffer end.
final class TruncatedBer extends SnmpError {
  const TruncatedBer();

  @override
  String get debugName => 'TruncatedBer';

  @override
  bool operator ==(Object other) => other is TruncatedBer;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'truncated BER value';
}

/// A high-tag-form tag or an unexpected tag appeared.
final class UnsupportedBerTag extends SnmpError {
  const UnsupportedBerTag(this.tag);

  final int tag;

  @override
  String get debugName => 'UnsupportedBerTag';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedBerTag && other.tag == tag;

  @override
  int get hashCode => tag.hashCode;

  @override
  String toString() => 'unsupported BER tag 0x${_hex2(tag)}';
}

/// A 0x80 length octet appeared (indefinite form is rejected).
final class IndefiniteLength extends SnmpError {
  const IndefiniteLength();

  @override
  String get debugName => 'IndefiniteLength';

  @override
  bool operator ==(Object other) => other is IndefiniteLength;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'indefinite BER lengths are unsupported';
}

/// A long-form length had a leading zero or encoded < 128.
final class NonCanonicalLength extends SnmpError {
  const NonCanonicalLength();

  @override
  String get debugName => 'NonCanonicalLength';

  @override
  bool operator ==(Object other) => other is NonCanonicalLength;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'non-canonical BER length';
}

/// A length exceeded the addressable range.
final class LengthOverflow extends SnmpError {
  const LengthOverflow();

  @override
  String get debugName => 'LengthOverflow';

  @override
  bool operator ==(Object other) => other is LengthOverflow;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'BER length overflow';
}

/// Bytes remained after a complete value.
final class TrailingData extends SnmpError {
  const TrailingData();

  @override
  String get debugName => 'TrailingData';

  @override
  bool operator ==(Object other) => other is TrailingData;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'trailing data after SNMP message';
}

/// An integer had redundant leading bytes.
final class InvalidInteger extends SnmpError {
  const InvalidInteger();

  @override
  String get debugName => 'InvalidInteger';

  @override
  bool operator ==(Object other) => other is InvalidInteger;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'non-canonical BER integer';
}

/// An integer fell outside its target range.
final class IntegerOutOfRange extends SnmpError {
  const IntegerOutOfRange();

  @override
  String get debugName => 'IntegerOutOfRange';

  @override
  bool operator ==(Object other) => other is IntegerOutOfRange;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'BER integer is out of range';
}

/// A NULL-typed exception value carried bytes.
final class InvalidNull extends SnmpError {
  const InvalidNull();

  @override
  String get debugName => 'InvalidNull';

  @override
  bool operator ==(Object other) => other is InvalidNull;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'SNMP NULL value must be empty';
}

/// The message version was not 1 (SNMPv2c).
final class InvalidVersion extends SnmpError {
  const InvalidVersion(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidVersion';

  @override
  bool operator ==(Object other) =>
      other is InvalidVersion && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'SNMP message version must be $snmpV2cVersion, got $actual';
}

/// The response community differed from the request.
final class CommunityMismatch extends SnmpError {
  const CommunityMismatch();

  @override
  String get debugName => 'CommunityMismatch';

  @override
  bool operator ==(Object other) => other is CommunityMismatch;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'SNMP response community mismatch';
}

/// The PDU tag was not GetResponse (0xA2).
final class UnexpectedPdu extends SnmpError {
  const UnexpectedPdu(this.tag);

  final int tag;

  @override
  String get debugName => 'UnexpectedPdu';

  @override
  bool operator ==(Object other) => other is UnexpectedPdu && other.tag == tag;

  @override
  int get hashCode => tag.hashCode;

  @override
  String toString() => 'unexpected SNMP PDU tag 0x${_hex2(tag)}';
}

/// The response request id did not match the request.
final class RequestIdMismatch extends SnmpError {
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
      'SNMP response request id mismatch: expected $expected, got $actual';
}

/// The agent reported a nonzero error status or index.
final class AgentError extends SnmpError {
  const AgentError({required this.status, required this.index});

  final int status;
  final int index;

  @override
  String get debugName => 'AgentError';

  @override
  bool operator ==(Object other) =>
      other is AgentError && other.status == status && other.index == index;

  @override
  int get hashCode => Object.hash(status, index);

  @override
  String toString() => 'SNMP agent error status $status at index $index';
}

/// The binding count disagreed with the request OID count.
final class VariableBindingCount extends SnmpError {
  const VariableBindingCount({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'VariableBindingCount';

  @override
  bool operator ==(Object other) =>
      other is VariableBindingCount &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'SNMP response variable-binding count mismatch: expected $expected, got $actual';
}

/// A response OID broke the requested sequence.
final class OidMismatch extends SnmpError {
  const OidMismatch({
    required this.index,
    required this.expected,
    required this.actual,
  });

  final int index;
  final ObjectIdentifier expected;
  final ObjectIdentifier actual;

  @override
  String get debugName => 'OidMismatch';

  @override
  bool operator ==(Object other) =>
      other is OidMismatch &&
      other.index == index &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(index, expected, actual);

  @override
  String toString() =>
      'SNMP response OID mismatch at index $index: expected $expected, got $actual';
}

/// A binding carried an SNMP exception value.
final class ExceptionValue extends SnmpError {
  const ExceptionValue({required this.index, required this.tag});

  final int index;
  final int tag;

  @override
  String get debugName => 'ExceptionValue';

  @override
  bool operator ==(Object other) =>
      other is ExceptionValue && other.index == index && other.tag == tag;

  @override
  int get hashCode => Object.hash(index, tag);

  @override
  String toString() =>
      'SNMP response exception 0x${_hex2(tag)} at variable-binding index $index';
}

/// A binding value tag was not a supported type.
final class UnsupportedValueTag extends SnmpError {
  const UnsupportedValueTag(this.tag);

  final int tag;

  @override
  String get debugName => 'UnsupportedValueTag';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedValueTag && other.tag == tag;

  @override
  int get hashCode => tag.hashCode;

  @override
  String toString() => 'unsupported SNMP value tag 0x${_hex2(tag)}';
}

/// A binding value exceeded 1024 bytes.
final class ValueTooLarge extends SnmpError {
  const ValueTooLarge({required this.actual, required this.maximum});

  final int actual;
  final int maximum;

  @override
  String get debugName => 'ValueTooLarge';

  @override
  bool operator ==(Object other) =>
      other is ValueTooLarge &&
      other.actual == actual &&
      other.maximum == maximum;

  @override
  int get hashCode => Object.hash(actual, maximum);

  @override
  String toString() =>
      'SNMP value is $actual bytes, exceeding the $maximum-byte limit';
}

/// Renders the BER GET frame for [request] under [community].
List<int> encodeGetRequest(List<int> community, GetRequest request) {
  for (final byte in community) {
    _checkByte(byte, 'community');
  }
  _validateCommunity(community);
  _validateRequest(request);

  final bindings = <int>[];
  for (final oid in request.oids) {
    _validateOidArcs(oid._arcs);
    final binding = <int>[];
    _pushTlv(_tagObjectIdentifier, _encodeOid(oid), binding);
    _pushTlv(_tagNull, const [], binding);
    _pushTlv(_tagSequence, binding, bindings);
  }

  final pdu = <int>[];
  _pushTlv(_tagInteger, _encodeSigned(request.requestId), pdu);
  _pushTlv(_tagInteger, const [0], pdu);
  _pushTlv(_tagInteger, const [0], pdu);
  _pushTlv(_tagSequence, bindings, pdu);

  final message = <int>[];
  _pushTlv(_tagInteger, const [snmpV2cVersion], message);
  _pushTlv(_tagOctetString, community, message);
  _pushTlv(_tagGetRequest, pdu, message);
  final encoded = <int>[];
  _pushTlv(_tagSequence, message, encoded);
  if (encoded.length > maxDatagramBytes) {
    throw DatagramTooLarge(
      actual: encoded.length,
      maximum: maxDatagramBytes,
    );
  }
  return encoded;
}

/// Decodes one GET response correlated against [request].
GetResponse decodeGetResponse(
  List<int> bytes,
  List<int> expectedCommunity,
  GetRequest request,
) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  for (final byte in expectedCommunity) {
    _checkByte(byte, 'expectedCommunity');
  }
  _validateCommunity(expectedCommunity);
  _validateRequest(request);
  if (bytes.length > maxDatagramBytes) {
    throw DatagramTooLarge(
      actual: bytes.length,
      maximum: maxDatagramBytes,
    );
  }

  final root = _Reader(bytes);
  final message = root.readExpected(_tagSequence);
  root.finish();
  final fields = _Reader(message);
  final version = _decodeSigned(fields.readExpected(_tagInteger));
  if (version != snmpV2cVersion) {
    throw InvalidVersion(version);
  }
  final community = fields.readExpected(_tagOctetString);
  if (!_listEquals(community, expectedCommunity)) {
    throw const CommunityMismatch();
  }
  final pdu = fields.readTlv();
  if (pdu.tag != _tagGetResponse) {
    throw UnexpectedPdu(pdu.tag);
  }
  fields.finish();

  final pduFields = _Reader(pdu.value);
  final requestId = _decodeI32(pduFields.readExpected(_tagInteger));
  if (requestId != request.requestId) {
    throw RequestIdMismatch(
      expected: request.requestId,
      actual: requestId,
    );
  }
  final errorStatus = _decodeSigned(pduFields.readExpected(_tagInteger));
  final errorIndex = _decodeSigned(pduFields.readExpected(_tagInteger));
  if (errorStatus != 0 || errorIndex != 0) {
    throw AgentError(status: errorStatus, index: errorIndex);
  }
  final bindings = pduFields.readExpected(_tagSequence);
  pduFields.finish();

  final bindingReader = _Reader(bindings);
  final decoded = <_RawBinding>[];
  while (!bindingReader.isFinished) {
    final binding = _Reader(bindingReader.readExpected(_tagSequence));
    final oid = _decodeOid(binding.readExpected(_tagObjectIdentifier));
    final value = binding.readTlv();
    binding.finish();
    decoded.add(_RawBinding(oid, value));
    if (decoded.length > maxOids) {
      throw VariableBindingCount(
        expected: request.oids.length,
        actual: decoded.length,
      );
    }
  }
  if (decoded.length != request.oids.length) {
    throw VariableBindingCount(
      expected: request.oids.length,
      actual: decoded.length,
    );
  }

  final variableBindings = <VariableBinding>[];
  for (var index = 0; index < decoded.length; index++) {
    final expectedOid = request.oids[index];
    final raw = decoded[index];
    if (raw.oid != expectedOid) {
      throw OidMismatch(
        index: index,
        expected: expectedOid,
        actual: raw.oid,
      );
    }
    variableBindings.add(
      VariableBinding(
        oid: expectedOid,
        value: _decodeValue(index, raw.value),
      ),
    );
  }
  return GetResponse(
    requestId: requestId,
    variableBindings: variableBindings,
  );
}

class _RawBinding {
  const _RawBinding(this.oid, this.value);

  final ObjectIdentifier oid;
  final _Tlv value;
}

void _validateCommunity(List<int> community) {
  if (community.isEmpty || community.length > maxCommunityBytes) {
    throw InvalidCommunityLength(community.length);
  }
}

void _validateOidArcs(List<int> arcs) {
  if (arcs.length < 2 || arcs.length > maxOidArcs) {
    throw InvalidOid('OID must contain between 2 and $maxOidArcs arcs');
  }
  if (arcs[0] > 2 || (arcs[0] < 2 && arcs[1] > 39)) {
    throw const InvalidOid(
      'first arc must be 0..2 and second arc must be 0..39 when the first arc is 0 or 1',
    );
  }
  if (arcs[0] == 2 && arcs[1] > _u32Max - 80) {
    throw const InvalidOid(
      'second arc is too large for the first combined subidentifier',
    );
  }
}

SnmpValue _decodeValue(int index, _Tlv value) {
  if (value.value.length > maxValueBytes) {
    throw ValueTooLarge(
      actual: value.value.length,
      maximum: maxValueBytes,
    );
  }
  switch (value.tag) {
    case _tagInteger:
      return SnmpInteger(_decodeSigned(value.value));
    case _tagOctetString:
      return SnmpOctetString(List<int>.of(value.value));
    case _tagObjectIdentifier:
      return SnmpObjectIdentifier(_decodeOid(value.value));
    case _tagIpAddress when value.value.length == 4:
      return SnmpIpAddress(List<int>.of(value.value));
    case _tagIpAddress:
      throw UnsupportedValueTag(value.tag);
    case _tagCounter32:
      return SnmpCounter32(_decodeU32(value.value));
    case _tagGauge32:
      return SnmpGauge32(_decodeU32(value.value));
    case _tagTimeTicks:
      return SnmpTimeTicks(_decodeU32(value.value));
    case _tagCounter64:
      return SnmpCounter64(_decodeUnsigned(value.value));
    case _tagNoSuchObject:
    case _tagNoSuchInstance:
    case _tagEndOfMibView:
      // Non-empty exception values report InvalidNull; empty ones
      // report the exception. Plain NULL skips the content check.
      if (value.value.isNotEmpty) throw const InvalidNull();
      throw ExceptionValue(index: index, tag: value.tag);
    case _tagNull:
      throw ExceptionValue(index: index, tag: value.tag);
    default:
      throw UnsupportedValueTag(value.tag);
  }
}

List<int> _encodeOid(ObjectIdentifier oid) {
  final arcs = oid._arcs;
  _validateOidArcs(arcs);
  final bytes = <int>[];
  _encodeSubidentifier(arcs[0] * 40 + arcs[1], bytes);
  for (var i = 2; i < arcs.length; i++) {
    _encodeSubidentifier(arcs[i], bytes);
  }
  return bytes;
}

ObjectIdentifier _decodeOid(List<int> bytes) {
  if (bytes.isEmpty) {
    throw const InvalidOid('OID BER value is empty');
  }
  final values = <int>[];
  var position = 0;
  while (position < bytes.length) {
    if (values.length >= maxOidArcs - 1) {
      throw const InvalidOid('OID contains too many arcs');
    }
    final start = position;
    var value = 0;
    while (true) {
      if (position >= bytes.length) throw const TruncatedBer();
      final byte = bytes[position];
      position += 1;
      if (position - start > 5 || value > ((_u32Max + 80) >> 7)) {
        throw const InvalidOid('OID subidentifier overflow');
      }
      if (position - start == 1 && byte == 0x80) {
        throw const InvalidOid('OID subidentifier is not canonical');
      }
      value = (value << 7) | (byte & 0x7f);
      if (byte & 0x80 == 0) break;
    }
    values.add(value);
  }
  // Nonempty: the outer loop runs at least once over nonempty bytes,
  // and each pass either throws or pushes.
  final first = values[0];
  final int firstArc;
  final int secondArc;
  if (first < 40) {
    firstArc = 0;
    secondArc = first;
  } else if (first < 80) {
    firstArc = 1;
    secondArc = first - 40;
  } else {
    firstArc = 2;
    secondArc = first - 80;
  }
  // Provably dead (in the Rust source too): the overflow gate caps
  // every subidentifier at 33554431 << 7 | 127 = 2^32 - 1, so the
  // second arc (first - 80) and the rest can never exceed u32::MAX.
  if (secondArc > _u32Max) {
    throw const InvalidOid('OID second arc is out of range');
  }
  final arcs = [firstArc, secondArc];
  for (var i = 1; i < values.length; i++) {
    if (values[i] > _u32Max) {
      throw const InvalidOid('OID arc is out of range');
    }
    arcs.add(values[i]);
  }
  return ObjectIdentifier(arcs);
}

void _encodeSubidentifier(int value, List<int> output) {
  final reversed = [value & 0x7f];
  value >>= 7;
  while (value > 0) {
    reversed.add((value & 0x7f) | 0x80);
    value >>= 7;
  }
  output.addAll(reversed.reversed);
}

List<int> _encodeSigned(int value) {
  final bytes = List<int>.generate(8, (i) => (value >> (8 * (7 - i))) & 0xff);
  var start = 0;
  while (start < bytes.length - 1 &&
      ((bytes[start] == 0 && bytes[start + 1] & 0x80 == 0) ||
          (bytes[start] == 0xff && bytes[start + 1] & 0x80 != 0))) {
    start += 1;
  }
  return bytes.sublist(start);
}

int _decodeI32(List<int> bytes) {
  final value = _decodeSigned(bytes);
  if (value < _i32Min || value > _i32Max) {
    throw const IntegerOutOfRange();
  }
  return value;
}

int _decodeSigned(List<int> bytes) {
  if (bytes.isEmpty || bytes.length > 8) {
    throw const IntegerOutOfRange();
  }
  if (bytes.length > 1 &&
      ((bytes[0] == 0 && bytes[1] & 0x80 == 0) ||
          (bytes[0] == 0xff && bytes[1] & 0x80 != 0))) {
    throw const InvalidInteger();
  }
  // BigInt magnitude avoids any wraparound assumption: an N-byte
  // two's complement always fits Dart int for N <= 8.
  var magnitude = BigInt.zero;
  for (final byte in bytes) {
    magnitude = (magnitude << 8) | BigInt.from(byte);
  }
  if (bytes[0] & 0x80 == 0) return magnitude.toInt();
  return (magnitude - (BigInt.one << (8 * bytes.length))).toInt();
}

int _decodeU32(List<int> bytes) {
  final value = _decodeUnsigned(bytes);
  if (value > BigInt.from(_u32Max)) throw const IntegerOutOfRange();
  return value.toInt();
}

BigInt _decodeUnsigned(List<int> bytes) {
  if (bytes.isEmpty || bytes.length > 9 || bytes[0] & 0x80 != 0) {
    throw const IntegerOutOfRange();
  }
  if (bytes.length > 1 && bytes[0] == 0 && bytes[1] & 0x80 == 0) {
    throw const InvalidInteger();
  }
  var body = bytes;
  if (bytes.length == 9) {
    if (bytes[0] != 0) throw const IntegerOutOfRange();
    body = bytes.sublist(1);
  }
  var value = BigInt.zero;
  for (final byte in body) {
    value = (value << 8) | BigInt.from(byte);
  }
  return value;
}

void _pushTlv(int tag, List<int> value, List<int> output) {
  output.add(tag);
  _encodeLength(value.length, output);
  output.addAll(value);
}

void _encodeLength(int length, List<int> output) {
  if (length < 128) {
    output.add(length);
    return;
  }
  final reversed = <int>[];
  var rest = length;
  while (rest > 0) {
    reversed.add(rest & 0xff);
    rest >>= 8;
  }
  final bytes = reversed.reversed.toList();
  output.add(0x80 | bytes.length);
  output.addAll(bytes);
}

class _Tlv {
  const _Tlv(this.tag, this.value);

  final int tag;
  final List<int> value;
}

class _Reader {
  _Reader(this.bytes);

  final List<int> bytes;
  int position = 0;

  bool get isFinished => position == bytes.length;

  void finish() {
    if (!isFinished) throw const TrailingData();
  }

  List<int> readExpected(int tag) {
    final value = readTlv();
    if (value.tag != tag) throw UnsupportedBerTag(value.tag);
    return value.value;
  }

  _Tlv readTlv() {
    if (position >= bytes.length) throw const TruncatedBer();
    final tag = bytes[position];
    position += 1;
    if (tag & 0x1f == 0x1f) throw UnsupportedBerTag(tag);
    if (position >= bytes.length) throw const TruncatedBer();
    final first = bytes[position];
    position += 1;
    final BigInt wideLength;
    if (first & 0x80 == 0) {
      wideLength = BigInt.from(first);
    } else {
      final octets = first & 0x7f;
      if (octets == 0) throw const IndefiniteLength();
      // `size_of::<usize>()` on the 64-bit targets this lane mirrors.
      if (octets > 8) throw const LengthOverflow();
      if (position + octets > bytes.length) throw const TruncatedBer();
      final lengthBytes = bytes.sublist(position, position + octets);
      position += octets;
      if (lengthBytes[0] == 0) throw const NonCanonicalLength();
      var wide = BigInt.zero;
      for (final byte in lengthBytes) {
        wide = (wide << 8) | BigInt.from(byte);
      }
      if (wide < BigInt.from(128)) throw const NonCanonicalLength();
      // Provably dead (in the Rust source too): at most 8 octets reach
      // here, so `wide` tops out at exactly 2^64 - 1 and the checked
      // accumulation cannot overflow — only the `end` sum below can.
      if (wide > _u64Max) throw const LengthOverflow();
      wideLength = wide;
    }
    // `position.checked_add(length)`, then the bounds check — all in
    // BigInt, since `.toInt()` truncates past 2^63 - 1.
    final end = BigInt.from(position) + wideLength;
    if (end > _u64Max) throw const LengthOverflow();
    if (end > BigInt.from(bytes.length)) throw const TruncatedBer();
    final value = bytes.sublist(position, end.toInt());
    position = end.toInt();
    return _Tlv(tag, value);
  }
}
