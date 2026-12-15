/// Strict bounded KNXnet/IP Search Request and Search Response framing.
///
/// Transcribed from the Rust `knxnet-ip-protocol` crate: the same
/// request encoding, the same HPAI/DIB gates in the same order, and the
/// same 19-variant error vocabulary with byte-exact messages.
library;

/// Crate version this lane mirrors.
const String version = '0.1.0';

/// Default KNXnet/IP UDP port.
const int knxnetIpDefaultPort = 3671;

/// KNXnet/IP system multicast address (224.0.23.12).
const KnxIpv4Address knxnetIpSystemMulticast = KnxIpv4Address(224, 0, 23, 12);

/// Largest accepted datagram, in bytes.
const int maxKnxnetIpDatagramBytes = 1024;

const int _headerLength = 6;
const int _protocolVersion = 0x10;
const int _searchRequest = 0x0201;
const int _searchResponse = 0x0202;
const int _hpaiLength = 8;
const int _hostProtocolUdpIpv4 = 1;
const int _deviceInfoDib = 1;
const int _supportedServiceFamiliesDib = 2;
const int _deviceInfoLength = 54;
const int _friendlyNameLength = 30;
const int _coreServiceFamily = 2;

/// The Rust `u8`/`u16` bounds surface as [RangeError] in Dart:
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

/// An IPv4 address: four octets with the Rust `Ipv4Addr` predicates and
/// dotted-quad display. Hand-rolled (like the tls-server-identity lane)
/// because `InternetAddress` lives in `dart:io` and parses differently.
/// The const constructor suits literals (checked at compile time);
/// prefer [KnxIpv4Address.checked] for runtime values.
final class KnxIpv4Address {
  const KnxIpv4Address(this.a, this.b, this.c, this.d)
      : assert(a >= 0 && a <= 0xff),
        assert(b >= 0 && b <= 0xff),
        assert(c >= 0 && c <= 0xff),
        assert(d >= 0 && d <= 0xff);

  /// Builds an address from four octets, enforcing the byte range even
  /// where asserts are disabled (`dart run` disables them).
  factory KnxIpv4Address.checked(int a, int b, int c, int d) {
    _checkByte(a, 'a');
    _checkByte(b, 'b');
    _checkByte(c, 'c');
    _checkByte(d, 'd');
    return KnxIpv4Address(a, b, c, d);
  }

  final int a;
  final int b;
  final int c;
  final int d;

  List<int> get octets => [a, b, c, d];

  bool get isUnspecified => a == 0 && b == 0 && c == 0 && d == 0;

  bool get isBroadcast => a == 0xff && b == 0xff && c == 0xff && d == 0xff;

  bool get isMulticast => a >= 224 && a <= 239;

  @override
  bool operator ==(Object other) =>
      other is KnxIpv4Address &&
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
/// [KnxSocketAddress.checked] for runtime values (see [KnxIpv4Address]).
final class KnxSocketAddress {
  const KnxSocketAddress(this.address, this.port)
      : assert(port >= 0 && port <= 0xffff);

  /// Builds an endpoint, enforcing the port range even where asserts
  /// are disabled.
  factory KnxSocketAddress.checked(KnxIpv4Address address, int port) {
    _checkU16(port, 'port');
    return KnxSocketAddress(address, port);
  }

  final KnxIpv4Address address;
  final int port;

  @override
  bool operator ==(Object other) =>
      other is KnxSocketAddress &&
      other.address == address &&
      other.port == port;

  @override
  int get hashCode => Object.hash(address, port);

  @override
  String toString() => '$address:$port';
}

/// KNX medium from the Device Information DIB.
enum KnxMedium {
  twistedPair,
  powerLine,
  radioFrequency,
  internetProtocol;

  String get asString => switch (this) {
        KnxMedium.twistedPair => 'tp1',
        KnxMedium.powerLine => 'pl110',
        KnxMedium.radioFrequency => 'rf',
        KnxMedium.internetProtocol => 'ip',
      };

  int get asCode => switch (this) {
        KnxMedium.twistedPair => 0x02,
        KnxMedium.powerLine => 0x04,
        KnxMedium.radioFrequency => 0x10,
        KnxMedium.internetProtocol => 0x20,
      };

  static KnxMedium fromCode(int code) {
    _checkByte(code, 'code');
    return switch (code) {
      0x02 => KnxMedium.twistedPair,
      0x04 => KnxMedium.powerLine,
      0x10 => KnxMedium.radioFrequency,
      0x20 => KnxMedium.internetProtocol,
      _ => throw UnsupportedMedium(code),
    };
  }
}

/// One supported service family: id plus version.
final class SupportedServiceFamily {
  const SupportedServiceFamily({required this.familyId, required this.version});

  factory SupportedServiceFamily.checked({
    required int familyId,
    required int version,
  }) {
    _checkByte(familyId, 'familyId');
    _checkByte(version, 'version');
    return SupportedServiceFamily(familyId: familyId, version: version);
  }

  final int familyId;
  final int version;

  @override
  bool operator ==(Object other) =>
      other is SupportedServiceFamily &&
      other.familyId == familyId &&
      other.version == version;

  @override
  int get hashCode => Object.hash(familyId, version);

  @override
  String toString() => 'SupportedServiceFamily($familyId, v$version)';
}

bool _listEquals(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// One decoded KNXnet/IP Search Response.
final class SearchResponse {
  const SearchResponse({
    required this.controlEndpoint,
    required this.medium,
    required this.programmingMode,
    required this.individualAddress,
    required this.projectId,
    required this.installationId,
    required this.serialNumber,
    required this.routingMulticastAddress,
    required this.macAddress,
    required this.friendlyName,
    required this.supportedServiceFamilies,
  });

  final KnxSocketAddress controlEndpoint;
  final KnxMedium medium;
  final bool programmingMode;
  final int individualAddress;
  final int projectId;
  final int installationId;
  final List<int> serialNumber;
  final KnxIpv4Address? routingMulticastAddress;
  final List<int> macAddress;
  final String friendlyName;
  final List<SupportedServiceFamily> supportedServiceFamilies;

  /// Renders the individual address as `area.line.device`.
  String individualAddressString() =>
      '${individualAddress >> 12}.${(individualAddress >> 8) & 0x0f}.${individualAddress & 0xff}';

  /// Renders the serial number as lowercase hex without separators.
  String serialNumberHex() =>
      serialNumber.map((byte) => byte.toRadixString(16).padLeft(2, '0')).join();

  /// Renders the MAC address as lowercase colon-separated hex.
  String macAddressHex() => macAddress
      .map((byte) => byte.toRadixString(16).padLeft(2, '0'))
      .join(':');

  @override
  bool operator ==(Object other) =>
      other is SearchResponse &&
      other.controlEndpoint == controlEndpoint &&
      other.medium == medium &&
      other.programmingMode == programmingMode &&
      other.individualAddress == individualAddress &&
      other.projectId == projectId &&
      other.installationId == installationId &&
      _listEquals(other.serialNumber, serialNumber) &&
      other.routingMulticastAddress == routingMulticastAddress &&
      _listEquals(other.macAddress, macAddress) &&
      other.friendlyName == friendlyName &&
      other.supportedServiceFamilies.length ==
          supportedServiceFamilies.length &&
      [
        for (var i = 0; i < supportedServiceFamilies.length; i++)
          other.supportedServiceFamilies[i] == supportedServiceFamilies[i]
      ].every((equal) => equal);

  @override
  int get hashCode => Object.hash(
        controlEndpoint,
        medium,
        programmingMode,
        individualAddress,
        projectId,
        installationId,
        Object.hashAll(serialNumber),
        routingMulticastAddress,
        Object.hashAll(macAddress),
        friendlyName,
        Object.hashAll(supportedServiceFamilies),
      );

  @override
  String toString() => 'SearchResponse(${medium.asString} @ $controlEndpoint)';
}

/// Base of the 19-variant KNXnet/IP failure vocabulary. [toString]
/// mirrors the Rust `Display` text byte-for-byte; [debugName] is the
/// class name.
sealed class KnxnetIpError implements Exception {
  const KnxnetIpError();

  String get debugName;
}

/// The response endpoint was not explicit unicast UDP/IPv4.
final class InvalidResponseEndpoint extends KnxnetIpError {
  const InvalidResponseEndpoint(this.endpoint);

  final KnxSocketAddress endpoint;

  @override
  String get debugName => 'InvalidResponseEndpoint';

  @override
  bool operator ==(Object other) =>
      other is InvalidResponseEndpoint && other.endpoint == endpoint;

  @override
  int get hashCode => endpoint.hashCode;

  @override
  String toString() =>
      'KNXnet/IP response endpoint must be explicit unicast UDP/IPv4, got $endpoint';
}

/// Fewer than 16 bytes arrived.
final class DatagramTooShort extends KnxnetIpError {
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
  String toString() => 'KNXnet/IP datagram is too short: $actual bytes';
}

/// More than 1024 bytes arrived.
final class DatagramTooLarge extends KnxnetIpError {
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
      'KNXnet/IP datagram is $actual bytes, exceeding the $maximum-byte limit';
}

/// The header-length byte was not 6.
final class HeaderLength extends KnxnetIpError {
  const HeaderLength(this.actual);

  final int actual;

  @override
  String get debugName => 'HeaderLength';

  @override
  bool operator ==(Object other) =>
      other is HeaderLength && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'KNXnet/IP header length must be 6, got $actual';
}

/// The protocol-version byte was not 0x10.
final class ProtocolVersion extends KnxnetIpError {
  const ProtocolVersion(this.actual);

  final int actual;

  @override
  String get debugName => 'ProtocolVersion';

  @override
  bool operator ==(Object other) =>
      other is ProtocolVersion && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'KNXnet/IP protocol version must be 0x10, got 0x${actual.toRadixString(16).padLeft(2, '0')}';
}

/// The service type was not Search Response (0x0202).
final class ServiceType extends KnxnetIpError {
  const ServiceType(this.actual);

  final int actual;

  @override
  String get debugName => 'ServiceType';

  @override
  bool operator ==(Object other) =>
      other is ServiceType && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'KNXnet/IP service type must be Search Response (0x0202), got 0x${actual.toRadixString(16).padLeft(4, '0')}';
}

/// The declared total length did not equal the datagram length.
final class TotalLength extends KnxnetIpError {
  const TotalLength({required this.declared, required this.actual});

  final int declared;
  final int actual;

  @override
  String get debugName => 'TotalLength';

  @override
  bool operator ==(Object other) =>
      other is TotalLength &&
      other.declared == declared &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(declared, actual);

  @override
  String toString() =>
      'KNXnet/IP total length declares $declared bytes but datagram contains $actual';
}

/// The HPAI length byte was not 8.
final class HpaiLength extends KnxnetIpError {
  const HpaiLength(this.actual);

  final int actual;

  @override
  String get debugName => 'HpaiLength';

  @override
  bool operator ==(Object other) =>
      other is HpaiLength && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'KNXnet/IP HPAI length must be 8, got $actual';
}

/// The HPAI host protocol was not UDP/IPv4 (1).
final class HostProtocol extends KnxnetIpError {
  const HostProtocol(this.actual);

  final int actual;

  @override
  String get debugName => 'HostProtocol';

  @override
  bool operator ==(Object other) =>
      other is HostProtocol && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'KNXnet/IP HPAI host protocol must be UDP/IPv4 (1), got $actual';
}

/// The response control endpoint was not explicit unicast.
final class InvalidControlEndpoint extends KnxnetIpError {
  const InvalidControlEndpoint(this.endpoint);

  final KnxSocketAddress endpoint;

  @override
  String get debugName => 'InvalidControlEndpoint';

  @override
  bool operator ==(Object other) =>
      other is InvalidControlEndpoint && other.endpoint == endpoint;

  @override
  int get hashCode => endpoint.hashCode;

  @override
  String toString() =>
      'KNXnet/IP Search Response contains invalid control endpoint $endpoint';
}

/// A DIB header ran past the datagram end.
final class TruncatedDib extends KnxnetIpError {
  const TruncatedDib();

  @override
  String get debugName => 'TruncatedDib';

  @override
  bool operator ==(Object other) => other is TruncatedDib;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'KNXnet/IP DIB is truncated';
}

/// A DIB failed its length rule.
final class DibLength extends KnxnetIpError {
  const DibLength({required this.dibType, required this.length});

  final int dibType;
  final int length;

  @override
  String get debugName => 'DibLength';

  @override
  bool operator ==(Object other) =>
      other is DibLength && other.dibType == dibType && other.length == length;

  @override
  int get hashCode => Object.hash(dibType, length);

  @override
  String toString() => 'KNXnet/IP DIB type $dibType has invalid length $length';
}

/// A required DIB type repeated.
final class DuplicateDib extends KnxnetIpError {
  const DuplicateDib(this.dibType);

  final int dibType;

  @override
  String get debugName => 'DuplicateDib';

  @override
  bool operator ==(Object other) =>
      other is DuplicateDib && other.dibType == dibType;

  @override
  int get hashCode => dibType.hashCode;

  @override
  String toString() => 'KNXnet/IP Search Response repeats DIB type $dibType';
}

/// A required DIB type never appeared.
final class MissingDib extends KnxnetIpError {
  const MissingDib(this.dibType);

  final int dibType;

  @override
  String get debugName => 'MissingDib';

  @override
  bool operator ==(Object other) =>
      other is MissingDib && other.dibType == dibType;

  @override
  int get hashCode => dibType.hashCode;

  @override
  String toString() => 'KNXnet/IP Search Response is missing DIB type $dibType';
}

/// The medium code was not a known KNX medium.
final class UnsupportedMedium extends KnxnetIpError {
  const UnsupportedMedium(this.actual);

  final int actual;

  @override
  String get debugName => 'UnsupportedMedium';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedMedium && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'unsupported KNX medium code 0x${actual.toRadixString(16).padLeft(2, '0')}';
}

/// The device serial number was all zero.
final class ZeroSerialNumber extends KnxnetIpError {
  const ZeroSerialNumber();

  @override
  String get debugName => 'ZeroSerialNumber';

  @override
  bool operator ==(Object other) => other is ZeroSerialNumber;

  @override
  int get hashCode => 1;

  @override
  String toString() =>
      'KNXnet/IP Device Information has an all-zero serial number';
}

/// The routing address was neither multicast nor unspecified.
final class RoutingMulticastAddress extends KnxnetIpError {
  const RoutingMulticastAddress(this.address);

  final KnxIpv4Address address;

  @override
  String get debugName => 'RoutingMulticastAddress';

  @override
  bool operator ==(Object other) =>
      other is RoutingMulticastAddress && other.address == address;

  @override
  int get hashCode => address.hashCode;

  @override
  String toString() =>
      'KNXnet/IP routing address must be multicast or unspecified, got $address';
}

/// The friendly name had an embedded NUL tail or control bytes.
final class FriendlyName extends KnxnetIpError {
  const FriendlyName();

  @override
  String get debugName => 'FriendlyName';

  @override
  bool operator ==(Object other) => other is FriendlyName;

  @override
  int get hashCode => 2;

  @override
  String toString() =>
      'KNXnet/IP friendly name contains embedded NUL or control bytes';
}

/// No advertised family was the Core family (2).
final class MissingCoreServiceFamily extends KnxnetIpError {
  const MissingCoreServiceFamily();

  @override
  String get debugName => 'MissingCoreServiceFamily';

  @override
  bool operator ==(Object other) => other is MissingCoreServiceFamily;

  @override
  int get hashCode => 3;

  @override
  String toString() =>
      'KNXnet/IP Search Response does not advertise the Core service family';
}

/// Renders the 14-byte Search Request answering to [responseEndpoint].
List<int> encodeSearchRequest(KnxSocketAddress responseEndpoint) {
  if (!_isExplicitUnicast(responseEndpoint)) {
    throw InvalidResponseEndpoint(responseEndpoint);
  }
  final totalLength = _headerLength + _hpaiLength;
  final bytes = <int>[
    _headerLength,
    _protocolVersion,
    (_searchRequest >> 8) & 0xff,
    _searchRequest & 0xff,
    (totalLength >> 8) & 0xff,
    totalLength & 0xff,
    _hpaiLength,
    _hostProtocolUdpIpv4,
    ...responseEndpoint.address.octets,
    (responseEndpoint.port >> 8) & 0xff,
    responseEndpoint.port & 0xff,
  ];
  return bytes;
}

/// Decodes one Search Response.
SearchResponse decodeSearchResponse(List<int> bytes) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  if (bytes.length < _headerLength + _hpaiLength + 2) {
    throw DatagramTooShort(bytes.length);
  }
  if (bytes.length > maxKnxnetIpDatagramBytes) {
    throw DatagramTooLarge(
      actual: bytes.length,
      maximum: maxKnxnetIpDatagramBytes,
    );
  }
  if (bytes[0] != _headerLength) throw HeaderLength(bytes[0]);
  if (bytes[1] != _protocolVersion) throw ProtocolVersion(bytes[1]);
  final serviceType = (bytes[2] << 8) | bytes[3];
  if (serviceType != _searchResponse) throw ServiceType(serviceType);
  final declared = (bytes[4] << 8) | bytes[5];
  if (declared != bytes.length) {
    throw TotalLength(declared: declared, actual: bytes.length);
  }

  var offset = _headerLength;
  final controlEndpoint = _decodeHpai(bytes, offset);
  offset += _hpaiLength;
  _DeviceInfo? deviceInfo;
  List<SupportedServiceFamily>? serviceFamilies;
  while (offset < bytes.length) {
    // Both header bytes are read before the length check: a trailing
    // lone byte reports TruncatedDib, never DibLength.
    if (offset + 1 >= bytes.length) throw const TruncatedDib();
    final length = bytes[offset];
    final dibType = bytes[offset + 1];
    if (length < 2 || offset + length > bytes.length) {
      throw DibLength(dibType: dibType, length: length);
    }
    final dib = bytes.sublist(offset, offset + length);
    if (dibType == _deviceInfoDib) {
      // Decoded BEFORE the duplicate check: a second malformed
      // Device Information reports its decode error, not a duplicate.
      final decoded = _decodeDeviceInfo(dib);
      if (deviceInfo != null) throw DuplicateDib(dibType);
      deviceInfo = decoded;
    } else if (dibType == _supportedServiceFamiliesDib) {
      // Duplicate-checked BEFORE decoding: any repeat reports, even a
      // malformed one. This asymmetry mirrors the source exactly.
      if (serviceFamilies != null) throw DuplicateDib(dibType);
      serviceFamilies = _decodeServiceFamilies(dib);
    }
    offset += length;
  }

  final device = deviceInfo;
  if (device == null) throw const MissingDib(_deviceInfoDib);
  final families = serviceFamilies;
  if (families == null) {
    throw const MissingDib(_supportedServiceFamiliesDib);
  }
  if (!families.any((family) => family.familyId == _coreServiceFamily)) {
    throw const MissingCoreServiceFamily();
  }
  return SearchResponse(
    controlEndpoint: controlEndpoint,
    medium: device.medium,
    programmingMode: device.programmingMode,
    individualAddress: device.individualAddress,
    projectId: device.projectId,
    installationId: device.installationId,
    serialNumber: device.serialNumber,
    routingMulticastAddress: device.routingMulticastAddress,
    macAddress: device.macAddress,
    friendlyName: device.friendlyName,
    supportedServiceFamilies: families,
  );
}

class _DeviceInfo {
  const _DeviceInfo({
    required this.medium,
    required this.programmingMode,
    required this.individualAddress,
    required this.projectId,
    required this.installationId,
    required this.serialNumber,
    required this.routingMulticastAddress,
    required this.macAddress,
    required this.friendlyName,
  });

  final KnxMedium medium;
  final bool programmingMode;
  final int individualAddress;
  final int projectId;
  final int installationId;
  final List<int> serialNumber;
  final KnxIpv4Address? routingMulticastAddress;
  final List<int> macAddress;
  final String friendlyName;
}

KnxSocketAddress _decodeHpai(List<int> bytes, int offset) {
  // Unreachable: the 16-byte minimum gate guarantees the 8-byte window
  // at offset 6 — kept to mirror the Rust `get(..)` truncation arm.
  if (offset + _hpaiLength > bytes.length) throw const TruncatedDib();
  final hpai = bytes.sublist(offset, offset + _hpaiLength);
  if (hpai[0] != _hpaiLength) throw HpaiLength(hpai[0]);
  if (hpai[1] != _hostProtocolUdpIpv4) throw HostProtocol(hpai[1]);
  final endpoint = KnxSocketAddress(
    KnxIpv4Address(hpai[2], hpai[3], hpai[4], hpai[5]),
    (hpai[6] << 8) | hpai[7],
  );
  if (!_isExplicitUnicast(endpoint)) {
    throw InvalidControlEndpoint(endpoint);
  }
  return endpoint;
}

_DeviceInfo _decodeDeviceInfo(List<int> dib) {
  if (dib.length != _deviceInfoLength) {
    throw DibLength(dibType: _deviceInfoDib, length: dib.length);
  }
  final serialNumber = dib.sublist(8, 14);
  if (serialNumber.every((byte) => byte == 0)) {
    throw const ZeroSerialNumber();
  }
  final routing = KnxIpv4Address(dib[14], dib[15], dib[16], dib[17]);
  final KnxIpv4Address? routingMulticastAddress;
  if (routing.isUnspecified) {
    routingMulticastAddress = null;
  } else if (routing.isMulticast) {
    routingMulticastAddress = routing;
  } else {
    throw RoutingMulticastAddress(routing);
  }
  final projectInstallation = (dib[6] << 8) | dib[7];
  return _DeviceInfo(
    medium: KnxMedium.fromCode(dib[2]),
    programmingMode: dib[3] & 1 != 0,
    individualAddress: (dib[4] << 8) | dib[5],
    projectId: projectInstallation >> 4,
    installationId: projectInstallation & 0x0f,
    serialNumber: serialNumber,
    routingMulticastAddress: routingMulticastAddress,
    macAddress: dib.sublist(18, 24),
    friendlyName:
        _decodeFriendlyName(dib.sublist(24, 24 + _friendlyNameLength)),
  );
}

List<SupportedServiceFamily> _decodeServiceFamilies(List<int> dib) {
  if (dib.length < 4 || dib.length.isOdd) {
    throw DibLength(dibType: _supportedServiceFamiliesDib, length: dib.length);
  }
  final families = <SupportedServiceFamily>[];
  for (var i = 2; i < dib.length; i += 2) {
    families.add(
      SupportedServiceFamily(familyId: dib[i], version: dib[i + 1]),
    );
  }
  // Sort + dedup mirrors the derived `Ord` (family id, then version).
  families.sort((a, b) {
    final byFamily = a.familyId.compareTo(b.familyId);
    if (byFamily != 0) return byFamily;
    return a.version.compareTo(b.version);
  });
  final deduped = <SupportedServiceFamily>[];
  for (final family in families) {
    if (deduped.isEmpty || deduped.last != family) deduped.add(family);
  }
  return deduped;
}

String _decodeFriendlyName(List<int> bytes) {
  var end = bytes.length;
  for (var i = 0; i < bytes.length; i++) {
    if (bytes[i] == 0) {
      end = i;
      break;
    }
  }
  for (var i = end; i < bytes.length; i++) {
    if (bytes[i] != 0) throw const FriendlyName();
  }
  for (var i = 0; i < end; i++) {
    if (bytes[i] < 0x20 || bytes[i] == 0x7f) throw const FriendlyName();
  }
  // Latin-1 mapping, like Rust `char::from(u8)`.
  return String.fromCharCodes(bytes.sublist(0, end));
}

bool _isExplicitUnicast(KnxSocketAddress endpoint) {
  final ip = endpoint.address;
  return endpoint.port != 0 &&
      !ip.isUnspecified &&
      !ip.isBroadcast &&
      !ip.isMulticast;
}
