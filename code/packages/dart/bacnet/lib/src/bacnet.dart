/// Bounded BACnet/IP discovery and Device-object property framing.
///
/// Transcribed from the Rust `bacnet-protocol` crate: the same BVLC,
/// NPDU, and APDU encoding, the same gates in the same order, and the
/// same 29-variant error vocabulary with byte-exact messages.
library;

/// Crate version this lane mirrors.
const String bacnetVersion = '0.1.0';

/// The default BACnet/IP UDP port (0xBAC0).
const int bacnetIpDefaultPort = 0xbac0;

/// The BACnet/IP BVLC type byte.
const int bacnetIpType = 0x81;

/// The maximum BACnet/IP datagram size in bytes.
const int maxBacnetIpDatagramBytes = 1497;

/// The maximum Device object instance (22 bits).
const int maxDeviceInstance = 0x3fffff;

const int _bvlcHeaderBytes = 4;
const int _bvlcForwardedOriginBytes = 6;
const int _npduVersion = 1;
const int _apduConfirmedRequest = 0x00;
const int _apduComplexAck = 0x30;
const int _apduUnconfirmedRequest = 0x10;
const int _serviceIAm = 0;
const int _serviceReadProperty = 12;
const int _serviceWhoIs = 8;
const int _objectTypeDevice = 8;
const int _maxCharacterStringBytes = 128;

void _checkByte(int value, String name) {
  if (value < 0 || value > 0xff) {
    throw RangeError.range(value, 0, 0xff, name);
  }
}

void _checkU32(int value, String name) {
  if (value < 0 || value > 0xffffffff) {
    throw RangeError.range(value, 0, 0xffffffff, name);
  }
}

/// An IPv4 address: four octets with dotted-quad display. Hand-rolled
/// (like the knxnet lane) because `InternetAddress` lives in `dart:io`
/// and parses differently. The const constructor suits literals
/// (checked at compile time); prefer [BacnetIpv4Address.checked] for
/// runtime values.
final class BacnetIpv4Address {
  const BacnetIpv4Address(this.a, this.b, this.c, this.d);

  factory BacnetIpv4Address.checked(int a, int b, int c, int d) {
    _checkByte(a, 'a');
    _checkByte(b, 'b');
    _checkByte(c, 'c');
    _checkByte(d, 'd');
    return BacnetIpv4Address(a, b, c, d);
  }

  final int a;
  final int b;
  final int c;
  final int d;

  @override
  bool operator ==(Object other) =>
      other is BacnetIpv4Address &&
      other.a == a &&
      other.b == b &&
      other.c == c &&
      other.d == d;

  @override
  int get hashCode => Object.hash(a, b, c, d);

  @override
  String toString() => '$a.$b.$c.$d';
}

/// An IPv4 UDP endpoint: address plus port, with the Rust
/// `SocketAddrV4` display (`a.b.c.d:port`). Prefer
/// [BacnetSocketAddress.checked] for runtime values.
final class BacnetSocketAddress {
  const BacnetSocketAddress(this.address, this.port);

  factory BacnetSocketAddress.checked(BacnetIpv4Address address, int port) {
    if (port < 0 || port > 0xffff) {
      throw RangeError.range(port, 0, 0xffff, 'port');
    }
    return BacnetSocketAddress(address, port);
  }

  final BacnetIpv4Address address;
  final int port;

  @override
  bool operator ==(Object other) =>
      other is BacnetSocketAddress &&
      other.address == address &&
      other.port == port;

  @override
  int get hashCode => Object.hash(address, port);

  @override
  String toString() => '$address:$port';
}

/// A Device-object property this lane reads.
enum DeviceProperty {
  applicationSoftwareVersion,
  firmwareRevision,
  modelName,
  objectName,
  protocolVersion,
  systemStatus,
  vendorIdentifier,
  vendorName;

  /// All properties in the source `ALL` order (not declaration order).
  static const List<DeviceProperty> all = [
    DeviceProperty.objectName,
    DeviceProperty.systemStatus,
    DeviceProperty.vendorName,
    DeviceProperty.vendorIdentifier,
    DeviceProperty.modelName,
    DeviceProperty.firmwareRevision,
    DeviceProperty.applicationSoftwareVersion,
    DeviceProperty.protocolVersion,
  ];

  int get id => switch (this) {
        DeviceProperty.applicationSoftwareVersion => 12,
        DeviceProperty.firmwareRevision => 44,
        DeviceProperty.modelName => 70,
        DeviceProperty.objectName => 77,
        DeviceProperty.protocolVersion => 98,
        DeviceProperty.systemStatus => 112,
        DeviceProperty.vendorIdentifier => 120,
        DeviceProperty.vendorName => 121,
      };

  String get asString => switch (this) {
        DeviceProperty.applicationSoftwareVersion =>
          'application_software_version',
        DeviceProperty.firmwareRevision => 'firmware_revision',
        DeviceProperty.modelName => 'model_name',
        DeviceProperty.objectName => 'object_name',
        DeviceProperty.protocolVersion => 'protocol_version',
        DeviceProperty.systemStatus => 'system_status',
        DeviceProperty.vendorIdentifier => 'vendor_identifier',
        DeviceProperty.vendorName => 'vendor_name',
      };

  int get _valueTag => switch (this) {
        DeviceProperty.applicationSoftwareVersion ||
        DeviceProperty.firmwareRevision ||
        DeviceProperty.modelName ||
        DeviceProperty.objectName ||
        DeviceProperty.vendorName =>
          7,
        DeviceProperty.protocolVersion || DeviceProperty.vendorIdentifier => 2,
        DeviceProperty.systemStatus => 9,
      };
}

/// A ReadProperty request: invoke id, device instance, property.
///
/// [ReadPropertyRequest.create] guards the instance range like
/// `ReadPropertyRequest::new`. [ReadPropertyRequest.unchecked]
/// mirrors the Rust public struct fields for pre-validated values
/// (integer bounds still enforced — [encodeReadProperty] and
/// [decodeReadPropertyAck] re-validate).
final class ReadPropertyRequest {
  ReadPropertyRequest.unchecked({
    required int invokeId,
    required int deviceInstance,
    required this.property,
  })  : invokeId = invokeId,
        deviceInstance = deviceInstance {
    _checkByte(invokeId, 'invokeId');
    _checkU32(deviceInstance, 'deviceInstance');
  }

  factory ReadPropertyRequest.create(
    int invokeId,
    int deviceInstance,
    DeviceProperty property,
  ) {
    _checkByte(invokeId, 'invokeId');
    _checkU32(deviceInstance, 'deviceInstance');
    if (deviceInstance > maxDeviceInstance) {
      throw InvalidDeviceInstance(deviceInstance);
    }
    return ReadPropertyRequest.unchecked(
      invokeId: invokeId,
      deviceInstance: deviceInstance,
      property: property,
    );
  }

  final int invokeId;
  final int deviceInstance;
  final DeviceProperty property;

  @override
  bool operator ==(Object other) =>
      other is ReadPropertyRequest &&
      other.invokeId == invokeId &&
      other.deviceInstance == deviceInstance &&
      other.property == property;

  @override
  int get hashCode => Object.hash(invokeId, deviceInstance, property);

  @override
  String toString() =>
      'ReadPropertyRequest($invokeId, $deviceInstance, ${property.asString})';
}

/// One decoded property value.
sealed class ReadPropertyValue {
  const ReadPropertyValue();
}

/// A printable-ASCII character string.
final class CharacterStringValue extends ReadPropertyValue {
  const CharacterStringValue(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      other is CharacterStringValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CharacterStringValue($value)';
}

/// An enumerated value.
final class EnumeratedValue extends ReadPropertyValue {
  const EnumeratedValue(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is EnumeratedValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'EnumeratedValue($value)';
}

/// An unsigned value.
final class UnsignedValue extends ReadPropertyValue {
  const UnsignedValue(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is UnsignedValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'UnsignedValue($value)';
}

/// A Who-Is request: all devices or one instance range.
sealed class WhoIsRequest {
  const WhoIsRequest();
}

/// A Who-Is broadcast to every device.
final class WhoIsAll extends WhoIsRequest {
  const WhoIsAll();

  @override
  bool operator ==(Object other) => other is WhoIsAll;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'WhoIsAll()';
}

/// A Who-Is broadcast bounded to one instance range. The const
/// constructor suits literals; [encodeWhoIs] validates the range.
final class WhoIsRange extends WhoIsRequest {
  const WhoIsRange({required this.lowLimit, required this.highLimit});

  final int lowLimit;
  final int highLimit;

  @override
  bool operator ==(Object other) =>
      other is WhoIsRange &&
      other.lowLimit == lowLimit &&
      other.highLimit == highLimit;

  @override
  int get hashCode => Object.hash(lowLimit, highLimit);

  @override
  String toString() => 'WhoIsRange($lowLimit..=$highLimit)';
}

/// A BVLC function this lane decodes.
enum BvlcFunction {
  forwardedNpdu,
  originalUnicastNpdu,
  originalBroadcastNpdu;

  int get code => switch (this) {
        BvlcFunction.forwardedNpdu => 0x04,
        BvlcFunction.originalUnicastNpdu => 0x0a,
        BvlcFunction.originalBroadcastNpdu => 0x0b,
      };

  String get asString => switch (this) {
        BvlcFunction.forwardedNpdu => 'forwarded_npdu',
        BvlcFunction.originalUnicastNpdu => 'original_unicast_npdu',
        BvlcFunction.originalBroadcastNpdu => 'original_broadcast_npdu',
      };
}

BvlcFunction _bvlcFunctionFromCode(int code) => switch (code) {
      0x04 => BvlcFunction.forwardedNpdu,
      0x0a => BvlcFunction.originalUnicastNpdu,
      0x0b => BvlcFunction.originalBroadcastNpdu,
      _ => throw UnsupportedBvlcFunction(code),
    };

/// I-Am segmentation support.
enum SegmentationSupport {
  segmentedBoth,
  segmentedTransmit,
  segmentedReceive,
  noSegmentation;

  String get asString => switch (this) {
        SegmentationSupport.segmentedBoth => 'segmented_both',
        SegmentationSupport.segmentedTransmit => 'segmented_transmit',
        SegmentationSupport.segmentedReceive => 'segmented_receive',
        SegmentationSupport.noSegmentation => 'no_segmentation',
      };
}

SegmentationSupport _segmentationFromValue(int value) => switch (value) {
      0 => SegmentationSupport.segmentedBoth,
      1 => SegmentationSupport.segmentedTransmit,
      2 => SegmentationSupport.segmentedReceive,
      3 => SegmentationSupport.noSegmentation,
      _ => throw InvalidSegmentation(value),
    };

/// A decoded I-Am response.
final class IAmResponse {
  const IAmResponse({
    required this.deviceInstance,
    required this.maxApduLengthAccepted,
    required this.segmentationSupported,
    required this.vendorId,
    required this.bvlcFunction,
    required this.forwardedFrom,
  });

  final int deviceInstance;
  final int maxApduLengthAccepted;
  final SegmentationSupport segmentationSupported;
  final int vendorId;
  final BvlcFunction bvlcFunction;
  final BacnetSocketAddress? forwardedFrom;

  @override
  bool operator ==(Object other) =>
      other is IAmResponse &&
      other.deviceInstance == deviceInstance &&
      other.maxApduLengthAccepted == maxApduLengthAccepted &&
      other.segmentationSupported == segmentationSupported &&
      other.vendorId == vendorId &&
      other.bvlcFunction == bvlcFunction &&
      other.forwardedFrom == forwardedFrom;

  @override
  int get hashCode => Object.hash(
        deviceInstance,
        maxApduLengthAccepted,
        segmentationSupported,
        vendorId,
        bvlcFunction,
        forwardedFrom,
      );

  @override
  String toString() =>
      'IAmResponse($deviceInstance, $maxApduLengthAccepted, ${segmentationSupported.asString}, $vendorId, ${bvlcFunction.asString}, $forwardedFrom)';
}

String _hex2(int byte) => byte.toRadixString(16).padLeft(2, '0');

/// Base of the 29-variant BACnet failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class BacnetError implements Exception {
  const BacnetError();

  String get debugName;
}

/// A Who-Is range with low > high or high past the instance ceiling.
final class InvalidWhoIsRange extends BacnetError {
  const InvalidWhoIsRange({required this.lowLimit, required this.highLimit});

  final int lowLimit;
  final int highLimit;

  @override
  String get debugName => 'InvalidWhoIsRange';

  @override
  bool operator ==(Object other) =>
      other is InvalidWhoIsRange &&
      other.lowLimit == lowLimit &&
      other.highLimit == highLimit;

  @override
  int get hashCode => Object.hash(lowLimit, highLimit);

  @override
  String toString() => 'BACnet Who-Is range $lowLimit..=$highLimit is invalid';
}

/// A Device instance past 0x3FFFFF.
final class InvalidDeviceInstance extends BacnetError {
  const InvalidDeviceInstance(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidDeviceInstance';

  @override
  bool operator ==(Object other) =>
      other is InvalidDeviceInstance && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet Device instance $actual exceeds $maxDeviceInstance';
}

/// Fewer bytes than the BVLC/NPDU minimum arrived.
final class DatagramTooShort extends BacnetError {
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
  String toString() => 'BACnet/IP datagram is too short: $actual bytes';
}

/// More than 1497 bytes arrived.
final class DatagramTooLarge extends BacnetError {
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
      'BACnet/IP datagram is $actual bytes, exceeding the $maximum-byte limit';
}

/// The BVLC type byte was not 0x81.
final class BvlcType extends BacnetError {
  const BvlcType(this.actual);

  final int actual;

  @override
  String get debugName => 'BvlcType';

  @override
  bool operator ==(Object other) => other is BvlcType && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet/IP BVLC type must be 0x81, got 0x${_hex2(actual)}';
}

/// The BVLC function was not forwarded/unicast/broadcast (or a
/// property ack arrived under a non-unicast function).
final class UnsupportedBvlcFunction extends BacnetError {
  const UnsupportedBvlcFunction(this.actual);

  final int actual;

  @override
  String get debugName => 'UnsupportedBvlcFunction';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedBvlcFunction && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'unsupported BACnet/IP BVLC function 0x${_hex2(actual)}';
}

/// The declared BVLC length did not equal the datagram length.
final class BvlcLength extends BacnetError {
  const BvlcLength({required this.declared, required this.actual});

  final int declared;
  final int actual;

  @override
  String get debugName => 'BvlcLength';

  @override
  bool operator ==(Object other) =>
      other is BvlcLength &&
      other.declared == declared &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(declared, actual);

  @override
  String toString() =>
      'BACnet/IP BVLC length declares $declared bytes but datagram contains $actual';
}

/// The NPDU version byte was not 1.
final class NpduVersion extends BacnetError {
  const NpduVersion(this.actual);

  final int actual;

  @override
  String get debugName => 'NpduVersion';

  @override
  bool operator ==(Object other) =>
      other is NpduVersion && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'BACnet NPDU version must be 1, got $actual';
}

/// The NPDU control byte carried disallowed bits.
final class ReservedNpduControl extends BacnetError {
  const ReservedNpduControl(this.actual);

  final int actual;

  @override
  String get debugName => 'ReservedNpduControl';

  @override
  bool operator ==(Object other) =>
      other is ReservedNpduControl && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet NPDU control has reserved bits set: 0x${_hex2(actual)}';
}

/// The NPDU carried a network-layer message, not an application one.
final class NetworkLayerMessage extends BacnetError {
  const NetworkLayerMessage();

  @override
  String get debugName => 'NetworkLayerMessage';

  @override
  bool operator ==(Object other) => other is NetworkLayerMessage;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'BACnet I-Am must be an application message';
}

/// NPDU address fields ran past the datagram end.
final class TruncatedNpduAddress extends BacnetError {
  const TruncatedNpduAddress();

  @override
  String get debugName => 'TruncatedNpduAddress';

  @override
  bool operator ==(Object other) => other is TruncatedNpduAddress;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'BACnet NPDU address fields are truncated';
}

/// The APDU type byte was not the expected PDU.
final class ApduType extends BacnetError {
  const ApduType(this.actual);

  final int actual;

  @override
  String get debugName => 'ApduType';

  @override
  bool operator ==(Object other) => other is ApduType && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'unexpected BACnet APDU type 0x${_hex2(actual)}';
}

/// The APDU service choice was not the expected service.
final class ServiceChoice extends BacnetError {
  const ServiceChoice(this.actual);

  final int actual;

  @override
  String get debugName => 'ServiceChoice';

  @override
  bool operator ==(Object other) =>
      other is ServiceChoice && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'unexpected BACnet APDU service choice $actual';
}

/// An application tag number disagreed with the expected one.
final class ApplicationTag extends BacnetError {
  const ApplicationTag({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ApplicationTag';

  @override
  bool operator ==(Object other) =>
      other is ApplicationTag &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() => 'BACnet application tag must be $expected, got $actual';
}

/// An application value length fell outside its 1–4 range.
final class InvalidApplicationLength extends BacnetError {
  const InvalidApplicationLength({required this.tag, required this.length});

  final int tag;
  final int length;

  @override
  String get debugName => 'InvalidApplicationLength';

  @override
  bool operator ==(Object other) =>
      other is InvalidApplicationLength &&
      other.tag == tag &&
      other.length == length;

  @override
  int get hashCode => Object.hash(tag, length);

  @override
  String toString() =>
      'BACnet application tag $tag has unsupported length $length';
}

/// An application header or value ran past the datagram end.
final class TruncatedApplicationValue extends BacnetError {
  const TruncatedApplicationValue({required this.tag});

  final int tag;

  @override
  String get debugName => 'TruncatedApplicationValue';

  @override
  bool operator ==(Object other) =>
      other is TruncatedApplicationValue && other.tag == tag;

  @override
  int get hashCode => tag.hashCode;

  @override
  String toString() => 'BACnet application tag $tag is truncated';
}

/// An object id named a non-Device object type.
final class ObjectType extends BacnetError {
  const ObjectType(this.actual);

  final int actual;

  @override
  String get debugName => 'ObjectType';

  @override
  bool operator ==(Object other) =>
      other is ObjectType && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet I-Am object type must be Device (8), got $actual';
}

/// A u16 field decoded past 0xFFFF, with the field name.
final class UnsignedOverflow extends BacnetError {
  const UnsignedOverflow({required this.field, required this.value});

  final String field;
  final int value;

  @override
  String get debugName => 'UnsignedOverflow';

  @override
  bool operator ==(Object other) =>
      other is UnsignedOverflow && other.field == field && other.value == value;

  @override
  int get hashCode => Object.hash(field, value);

  @override
  String toString() => 'BACnet $field value $value exceeds u16';
}

/// A segmentation value fell outside 0–3.
final class InvalidSegmentation extends BacnetError {
  const InvalidSegmentation(this.actual);

  final int actual;

  @override
  String get debugName => 'InvalidSegmentation';

  @override
  bool operator ==(Object other) =>
      other is InvalidSegmentation && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'BACnet segmentation value $actual is invalid';
}

/// The ack invoke id did not match the request.
final class InvokeId extends BacnetError {
  const InvokeId({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'InvokeId';

  @override
  bool operator ==(Object other) =>
      other is InvokeId && other.expected == expected && other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet invoke id mismatch: expected $expected, got $actual';
}

/// The ack Device instance did not match the request.
final class ObjectInstance extends BacnetError {
  const ObjectInstance({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ObjectInstance';

  @override
  bool operator ==(Object other) =>
      other is ObjectInstance &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet Device instance mismatch: expected $expected, got $actual';
}

/// The ack property id did not match the request.
final class PropertyIdentifier extends BacnetError {
  const PropertyIdentifier({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'PropertyIdentifier';

  @override
  bool operator ==(Object other) =>
      other is PropertyIdentifier &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet property identifier mismatch: expected $expected, got $actual';
}

/// A context tag number disagreed with the expected one.
final class ContextTag extends BacnetError {
  const ContextTag({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ContextTag';

  @override
  bool operator ==(Object other) =>
      other is ContextTag &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet context tag mismatch: expected $expected, got $actual';
}

/// An opening tag disagreed with the expected one.
final class OpeningTag extends BacnetError {
  const OpeningTag({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'OpeningTag';

  @override
  bool operator ==(Object other) =>
      other is OpeningTag &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet opening tag mismatch: expected $expected, got $actual';
}

/// A closing tag disagreed with the expected one.
final class ClosingTag extends BacnetError {
  const ClosingTag({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ClosingTag';

  @override
  bool operator ==(Object other) =>
      other is ClosingTag &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'BACnet closing tag mismatch: expected $expected, got $actual';
}

/// A character string named a non-ANSI encoding.
final class CharacterSet extends BacnetError {
  const CharacterSet(this.actual);

  final int actual;

  @override
  String get debugName => 'CharacterSet';

  @override
  bool operator ==(Object other) =>
      other is CharacterSet && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet character string must use ANSI X3.4 encoding 0, got $actual';
}

/// A character string length fell outside 1–128 content bytes.
final class CharacterStringLength extends BacnetError {
  const CharacterStringLength({required this.length, required this.maximum});

  final int length;
  final int maximum;

  @override
  String get debugName => 'CharacterStringLength';

  @override
  bool operator ==(Object other) =>
      other is CharacterStringLength &&
      other.length == length &&
      other.maximum == maximum;

  @override
  int get hashCode => Object.hash(length, maximum);

  @override
  String toString() =>
      'BACnet character string length $length is outside 1..=$maximum bytes';
}

/// A character string carried a non-printable byte.
final class NonPrintableCharacter extends BacnetError {
  const NonPrintableCharacter(this.actual);

  final int actual;

  @override
  String get debugName => 'NonPrintableCharacter';

  @override
  bool operator ==(Object other) =>
      other is NonPrintableCharacter && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'BACnet character string contains non-printable byte 0x${_hex2(actual)}';
}

/// Bytes remained after the decoded value.
final class TrailingBytes extends BacnetError {
  const TrailingBytes(this.actual);

  final int actual;

  @override
  String get debugName => 'TrailingBytes';

  @override
  bool operator ==(Object other) =>
      other is TrailingBytes && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'BACnet I-Am contains $actual trailing bytes';
}

class _Cursor {
  _Cursor(this.position);

  int position;
}

/// Renders the broadcast Who-Is frame.
List<int> encodeWhoIs(WhoIsRequest request) {
  final apdu = [_apduUnconfirmedRequest, _serviceWhoIs];
  switch (request) {
    case WhoIsAll():
      break;
    case WhoIsRange(lowLimit: final low, highLimit: final high):
      _checkU32(low, 'lowLimit');
      _checkU32(high, 'highLimit');
      if (low > high || high > maxDeviceInstance) {
        throw InvalidWhoIsRange(lowLimit: low, highLimit: high);
      }
      _encodeContextUnsigned(0, low, apdu);
      _encodeContextUnsigned(1, high, apdu);
  }

  final length = _bvlcHeaderBytes + 2 + apdu.length;
  return [
    bacnetIpType,
    BvlcFunction.originalBroadcastNpdu.code,
    (length >> 8) & 0xff,
    length & 0xff,
    _npduVersion,
    0,
    ...apdu,
  ];
}

/// Renders the unicast confirmed ReadProperty frame.
List<int> encodeReadProperty(ReadPropertyRequest request) {
  final validated = ReadPropertyRequest.create(
    request.invokeId,
    request.deviceInstance,
    request.property,
  );
  final objectId = (_objectTypeDevice << 22) | validated.deviceInstance;
  final apdu = [
    _apduConfirmedRequest,
    0x05,
    validated.invokeId,
    _serviceReadProperty,
    0x0c,
    (objectId >> 24) & 0xff,
    (objectId >> 16) & 0xff,
    (objectId >> 8) & 0xff,
    objectId & 0xff,
  ];
  _encodeContextUnsigned(1, validated.property.id, apdu);

  final length = _bvlcHeaderBytes + 2 + apdu.length;
  return [
    bacnetIpType,
    BvlcFunction.originalUnicastNpdu.code,
    (length >> 8) & 0xff,
    length & 0xff,
    _npduVersion,
    0x04,
    ...apdu,
  ];
}

/// Decodes one ReadProperty acknowledgement against its request.
ReadPropertyValue decodeReadPropertyAck(
  List<int> bytes,
  ReadPropertyRequest request,
) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  request = ReadPropertyRequest.create(
    request.invokeId,
    request.deviceInstance,
    request.property,
  );
  final header = _decodeBvlcNpdu(bytes);
  if (header.function != BvlcFunction.originalUnicastNpdu) {
    throw UnsupportedBvlcFunction(header.function.code);
  }
  if (header.control & 0x04 != 0) {
    throw ReservedNpduControl(header.control);
  }
  final cursor = _Cursor(header.offset);

  final apduType = _byteAt(bytes, cursor.position);
  if (apduType == null) throw const ApduType(0xff);
  if (apduType != _apduComplexAck) throw ApduType(apduType);
  cursor.position += 1;
  final invokeId = _byteAt(bytes, cursor.position);
  if (invokeId == null) {
    throw InvokeId(expected: request.invokeId, actual: 0);
  }
  if (invokeId != request.invokeId) {
    throw InvokeId(expected: request.invokeId, actual: invokeId);
  }
  cursor.position += 1;
  final service = _byteAt(bytes, cursor.position);
  if (service == null) throw const ServiceChoice(0xff);
  if (service != _serviceReadProperty) throw ServiceChoice(service);
  cursor.position += 1;

  final objectId = _readContextObjectIdentifier(bytes, cursor, 0);
  final objectType = objectId >> 22;
  if (objectType != _objectTypeDevice) throw ObjectType(objectType);
  final deviceInstance = objectId & maxDeviceInstance;
  if (deviceInstance != request.deviceInstance) {
    throw ObjectInstance(
      expected: request.deviceInstance,
      actual: deviceInstance,
    );
  }
  final propertyId = _readContextUnsigned(bytes, cursor, 1);
  if (propertyId != request.property.id) {
    throw PropertyIdentifier(
      expected: request.property.id,
      actual: propertyId,
    );
  }
  _readOpeningTag(bytes, cursor, 3);
  final ReadPropertyValue value;
  switch (request.property._valueTag) {
    case 7:
      value = CharacterStringValue(_readCharacterString(bytes, cursor));
    case 9:
      value = EnumeratedValue(_readApplicationUnsigned(bytes, cursor, 9));
    default:
      value = UnsignedValue(_readApplicationUnsigned(bytes, cursor, 2));
  }
  _readClosingTag(bytes, cursor, 3);
  if (cursor.position != bytes.length) {
    throw TrailingBytes(bytes.length - cursor.position);
  }
  return value;
}

/// Decodes one I-Am broadcast.
IAmResponse decodeIAm(List<int> bytes) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  if (bytes.length < _bvlcHeaderBytes + 2 + 2) {
    throw DatagramTooShort(bytes.length);
  }
  if (bytes.length > maxBacnetIpDatagramBytes) {
    throw DatagramTooLarge(
      actual: bytes.length,
      maximum: maxBacnetIpDatagramBytes,
    );
  }
  if (bytes[0] != bacnetIpType) throw BvlcType(bytes[0]);
  final function = _bvlcFunctionFromCode(bytes[1]);
  final declared = (bytes[2] << 8) | bytes[3];
  if (declared != bytes.length) {
    throw BvlcLength(declared: declared, actual: bytes.length);
  }

  final BacnetSocketAddress? forwardedFrom;
  final _Cursor cursor;
  if (function == BvlcFunction.forwardedNpdu) {
    if (bytes.length < _bvlcHeaderBytes + _bvlcForwardedOriginBytes + 4) {
      throw DatagramTooShort(bytes.length);
    }
    // No validation: any origin bytes decode verbatim.
    forwardedFrom = BacnetSocketAddress(
      BacnetIpv4Address(bytes[4], bytes[5], bytes[6], bytes[7]),
      (bytes[8] << 8) | bytes[9],
    );
    cursor = _Cursor(_bvlcHeaderBytes + _bvlcForwardedOriginBytes);
  } else {
    forwardedFrom = null;
    cursor = _Cursor(_bvlcHeaderBytes);
  }

  final version = _byteAt(bytes, cursor.position);
  if (version != _npduVersion) throw NpduVersion(version ?? 0);
  cursor.position += 1;
  // Provably dead (in the Rust source too): the 8-byte minimum gate
  // covers the direct path (control at 5 < 8) and the 14-byte
  // forwarded gate covers the forwarded path (control at 11 < 14).
  final control = _byteAt(bytes, cursor.position);
  if (control == null) throw const TruncatedNpduAddress();
  cursor.position += 1;
  if (control & 0x50 != 0) throw ReservedNpduControl(control);
  if (control & 0x80 != 0) throw const NetworkLayerMessage();
  if (control & 0x20 != 0) {
    cursor.position = _skipNpduAddress(bytes, cursor.position, true);
  }
  if (control & 0x08 != 0) {
    cursor.position = _skipNpduAddress(bytes, cursor.position, false);
  }

  final apduType = _byteAt(bytes, cursor.position);
  if (apduType == null) throw const ApduType(0);
  if (apduType != _apduUnconfirmedRequest) throw ApduType(apduType);
  cursor.position += 1;
  final service = _byteAt(bytes, cursor.position);
  if (service == null) throw const ServiceChoice(0xff);
  if (service != _serviceIAm) throw ServiceChoice(service);
  cursor.position += 1;

  final objectId = _readObjectIdentifier(bytes, cursor);
  final objectType = objectId >> 22;
  if (objectType != _objectTypeDevice) throw ObjectType(objectType);
  final deviceInstance = objectId & maxDeviceInstance;
  final maxApdu = _readApplicationUnsigned(bytes, cursor, 2);
  if (maxApdu > 0xffff) {
    throw UnsignedOverflow(field: 'max APDU length', value: maxApdu);
  }
  final segmentation = _readApplicationUnsigned(bytes, cursor, 9);
  final vendor = _readApplicationUnsigned(bytes, cursor, 2);
  if (vendor > 0xffff) {
    throw UnsignedOverflow(field: 'vendor id', value: vendor);
  }
  if (cursor.position != bytes.length) {
    throw TrailingBytes(bytes.length - cursor.position);
  }

  // Segmentation validates LAST, after the trailing check — the order
  // the source struct literal evaluates in.
  return IAmResponse(
    deviceInstance: deviceInstance,
    maxApduLengthAccepted: maxApdu,
    segmentationSupported: _segmentationFromValue(segmentation),
    vendorId: vendor,
    bvlcFunction: function,
    forwardedFrom: forwardedFrom,
  );
}

int? _byteAt(List<int> bytes, int offset) =>
    offset < bytes.length ? bytes[offset] : null;

void _encodeContextUnsigned(int tag, int value, List<int> output) {
  final bytes = [
    (value >> 24) & 0xff,
    (value >> 16) & 0xff,
    (value >> 8) & 0xff,
    value & 0xff,
  ];
  var first = 3;
  for (var i = 0; i < 4; i++) {
    if (bytes[i] != 0) {
      first = i;
      break;
    }
  }
  final valueBytes = bytes.sublist(first);
  output.add((tag << 4) | 0x08 | valueBytes.length);
  output.addAll(valueBytes);
}

class _BvlcNpduHeader {
  const _BvlcNpduHeader({
    required this.function,
    required this.offset,
    required this.control,
  });

  final BvlcFunction function;
  final int offset;
  final int control;
}

_BvlcNpduHeader _decodeBvlcNpdu(List<int> bytes) {
  if (bytes.length < _bvlcHeaderBytes + 3) {
    throw DatagramTooShort(bytes.length);
  }
  if (bytes.length > maxBacnetIpDatagramBytes) {
    throw DatagramTooLarge(
      actual: bytes.length,
      maximum: maxBacnetIpDatagramBytes,
    );
  }
  if (bytes[0] != bacnetIpType) throw BvlcType(bytes[0]);
  final function = _bvlcFunctionFromCode(bytes[1]);
  final declared = (bytes[2] << 8) | bytes[3];
  if (declared != bytes.length) {
    throw BvlcLength(declared: declared, actual: bytes.length);
  }
  final cursor = _Cursor(
    function == BvlcFunction.forwardedNpdu
        ? _bvlcHeaderBytes + _bvlcForwardedOriginBytes
        : _bvlcHeaderBytes,
  );
  final version = _byteAt(bytes, cursor.position);
  if (version != _npduVersion) throw NpduVersion(version ?? 0);
  cursor.position += 1;
  final control = _byteAt(bytes, cursor.position);
  if (control == null) throw const TruncatedNpduAddress();
  cursor.position += 1;
  if (control & 0x50 != 0) throw ReservedNpduControl(control);
  if (control & 0x80 != 0) throw const NetworkLayerMessage();
  if (control & 0x20 != 0) {
    cursor.position = _skipNpduAddress(bytes, cursor.position, true);
  }
  if (control & 0x08 != 0) {
    cursor.position = _skipNpduAddress(bytes, cursor.position, false);
  }
  return _BvlcNpduHeader(
    function: function,
    offset: cursor.position,
    control: control,
  );
}

int _skipNpduAddress(List<int> bytes, int offset, bool destination) {
  // Offsets stay within small bounds (datagrams cap at 1497 bytes,
  // address lengths at 255), so plain addition plus the bounds check
  // is exactly the Rust `checked_add(...).filter(...)`.
  if (bytes.length - offset < 3) throw const TruncatedNpduAddress();
  offset += 2;
  final addressLength = bytes[offset];
  offset += 1;
  final end = offset + addressLength;
  if (end > bytes.length) throw const TruncatedNpduAddress();
  offset = end;
  if (destination) {
    if (offset + 1 > bytes.length) throw const TruncatedNpduAddress();
    offset += 1;
  }
  return offset;
}

int _readContextObjectIdentifier(
  List<int> bytes,
  _Cursor cursor,
  int expectedTag,
) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  final actualTag = header >> 4;
  if (actualTag != expectedTag || header & 0x08 == 0 || header & 0x07 != 4) {
    throw ContextTag(expected: expectedTag, actual: actualTag);
  }
  cursor.position += 1;
  if (cursor.position + 4 > bytes.length) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  final value = bytes.sublist(cursor.position, cursor.position + 4);
  cursor.position += 4;
  return (value[0] << 24) | (value[1] << 16) | (value[2] << 8) | value[3];
}

int _readContextUnsigned(
  List<int> bytes,
  _Cursor cursor,
  int expectedTag,
) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  final actualTag = header >> 4;
  if (actualTag != expectedTag || header & 0x08 == 0) {
    throw ContextTag(expected: expectedTag, actual: actualTag);
  }
  final length = header & 0x07;
  if (length < 1 || length > 4) {
    throw InvalidApplicationLength(tag: expectedTag, length: length);
  }
  cursor.position += 1;
  if (cursor.position + length > bytes.length) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  var value = 0;
  for (var i = 0; i < length; i++) {
    value = (value << 8) | bytes[cursor.position + i];
  }
  cursor.position += length;
  return value;
}

void _readOpeningTag(List<int> bytes, _Cursor cursor, int expectedTag) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw OpeningTag(expected: expectedTag, actual: 0xff);
  }
  if (header != (expectedTag << 4) | 0x0e) {
    throw OpeningTag(expected: expectedTag, actual: header >> 4);
  }
  cursor.position += 1;
}

void _readClosingTag(List<int> bytes, _Cursor cursor, int expectedTag) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw ClosingTag(expected: expectedTag, actual: 0xff);
  }
  if (header != (expectedTag << 4) | 0x0f) {
    throw ClosingTag(expected: expectedTag, actual: header >> 4);
  }
  cursor.position += 1;
}

String _readCharacterString(List<int> bytes, _Cursor cursor) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw const TruncatedApplicationValue(tag: 7);
  }
  if (header >> 4 != 7 || header & 0x08 != 0) {
    throw ApplicationTag(expected: 7, actual: header >> 4);
  }
  cursor.position += 1;
  var length = header & 0x07;
  // Only the length-5 form extends; 6 and 7 are literal lengths.
  if (length == 5) {
    final extended = _byteAt(bytes, cursor.position);
    if (extended == null) {
      throw const TruncatedApplicationValue(tag: 7);
    }
    length = extended;
    cursor.position += 1;
  }
  if (length < 2 || length - 1 > _maxCharacterStringBytes) {
    throw CharacterStringLength(
      length: length == 0 ? 0 : length - 1,
      maximum: _maxCharacterStringBytes,
    );
  }
  if (cursor.position + length > bytes.length) {
    throw const TruncatedApplicationValue(tag: 7);
  }
  final value = bytes.sublist(cursor.position, cursor.position + length);
  cursor.position += length;
  if (value[0] != 0) throw CharacterSet(value[0]);
  for (var i = 1; i < value.length; i++) {
    if (value[i] < 0x20 || value[i] > 0x7e) {
      throw NonPrintableCharacter(value[i]);
    }
  }
  return String.fromCharCodes(value.sublist(1));
}

int _readObjectIdentifier(List<int> bytes, _Cursor cursor) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw const TruncatedApplicationValue(tag: 12);
  }
  if (header != 0xc4) {
    throw ApplicationTag(expected: 12, actual: header >> 4);
  }
  cursor.position += 1;
  if (cursor.position + 4 > bytes.length) {
    throw const TruncatedApplicationValue(tag: 12);
  }
  final value = bytes.sublist(cursor.position, cursor.position + 4);
  cursor.position += 4;
  return (value[0] << 24) | (value[1] << 16) | (value[2] << 8) | value[3];
}

int _readApplicationUnsigned(
  List<int> bytes,
  _Cursor cursor,
  int expectedTag,
) {
  final header = _byteAt(bytes, cursor.position);
  if (header == null) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  final actualTag = header >> 4;
  if (actualTag != expectedTag || header & 0x08 != 0) {
    throw ApplicationTag(expected: expectedTag, actual: actualTag);
  }
  final length = header & 0x07;
  if (length < 1 || length > 4) {
    throw InvalidApplicationLength(tag: expectedTag, length: length);
  }
  cursor.position += 1;
  if (cursor.position + length > bytes.length) {
    throw TruncatedApplicationValue(tag: expectedTag);
  }
  var value = 0;
  for (var i = 0; i < length; i++) {
    value = (value << 8) | bytes[cursor.position + i];
  }
  cursor.position += length;
  return value;
}
