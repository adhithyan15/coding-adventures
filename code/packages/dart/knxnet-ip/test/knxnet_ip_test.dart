/// Reference mirrors and edge census for `coding_adventures_knxnet_ip`.
///
/// The `ref/` group transcribes the six Rust `#[test]`s one by one (same
/// vectors, same mutations, same assertions). The remaining groups pin
/// the encode gates, every decode length gate, the DIB duplicate
/// asymmetry, every medium/address rendering rule, all 19 error messages
/// byte-for-byte, the RangeError integer boundaries, and the value
/// semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_knxnet_ip/knxnet_ip.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The 74-byte valid Search Response from the Rust `response()` helper.
List<int> response() {
  final bytes = [
    6, 0x10, 0x02, 0x02, 0, 74, //
    8, 1, 192, 0, 2, 10, 0x0e, 0x57, //
    54, 1, 0x02, 1, 0x11, 0x0a, 0x12, 0x33, //
    1, 2, 3, 4, 5, 6, //
    224, 0, 23, 12, //
    0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
  ];
  final name = List.filled(30, 0);
  const label = 'KNX Interface';
  for (var i = 0; i < label.length; i++) {
    name[i] = label.codeUnitAt(i);
  }
  return [...bytes, ...name, 6, 2, 2, 1, 4, 1];
}

/// Copies [bytes], patches the total-length field, and returns the copy.
List<int> withLength(List<int> bytes) {
  final copy = List<int>.of(bytes);
  copy[4] = (copy.length >> 8) & 0xff;
  copy[5] = copy.length & 0xff;
  return copy;
}

/// Throws unless [fn] raises the [KnxnetIpError] equal to [want].
void expectError(void Function() fn, KnxnetIpError want) {
  try {
    fn();
  } on KnxnetIpError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

KnxSocketAddress sock(int a, int b, int c, int d, int port) =>
    KnxSocketAddress(KnxIpv4Address(a, b, c, d), port);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-search-request-with-explicit-response-endpoint', (_) {
      expect(
        encodeSearchRequest(sock(192, 0, 2, 5, 50000)),
      ).toEqual([6, 0x10, 0x02, 0x01, 0, 14, 8, 1, 192, 0, 2, 5, 0xc3, 0x50]);
      expectError(
        () => encodeSearchRequest(sock(0, 0, 0, 0, 50000)),
        InvalidResponseEndpoint(sock(0, 0, 0, 0, 50000)),
      );
      expectError(
        () => encodeSearchRequest(sock(224, 0, 23, 12, 3671)),
        InvalidResponseEndpoint(sock(224, 0, 23, 12, 3671)),
      );
      return const Pass();
    })
    ..add('ref/decodes-search-response-device-and-service-information', (_) {
      final decoded = decodeSearchResponse(response());
      expect(decoded.controlEndpoint.toString()).toEqual('192.0.2.10:3671');
      expect(decoded.medium == KnxMedium.twistedPair).toBeTruthy();
      expect(decoded.programmingMode).toBeTruthy();
      expect(decoded.individualAddressString()).toEqual('1.1.10');
      expect(decoded.projectId).toEqual(0x123);
      expect(decoded.installationId).toEqual(3);
      expect(decoded.serialNumberHex()).toEqual('010203040506');
      expect(
        decoded.routingMulticastAddress == knxnetIpSystemMulticast,
      ).toBeTruthy();
      expect(decoded.macAddressHex()).toEqual('aa:bb:cc:dd:ee:ff');
      expect(decoded.friendlyName).toEqual('KNX Interface');
      expect(decoded.supportedServiceFamilies.length).toEqual(2);
      return const Pass();
    })
    ..add('ref/rejects-header-and-length-mismatches', (_) {
      final badHeader = response();
      badHeader[0] = 7;
      expectError(
        () => decodeSearchResponse(badHeader),
        const HeaderLength(7),
      );
      final badService = response();
      badService[3] = 1;
      expectError(
        () => decodeSearchResponse(badService),
        const ServiceType(0x0201),
      );
      final badLength = response();
      badLength[5] -= 1;
      expectError(
        () => decodeSearchResponse(badLength),
        const TotalLength(declared: 73, actual: 74),
      );
      return const Pass();
    })
    ..add('ref/rejects-invalid-hpai-and-device-information', (_) {
      final badProtocol = response();
      badProtocol[7] = 2;
      expectError(
        () => decodeSearchResponse(badProtocol),
        const HostProtocol(2),
      );
      final zeroSerial = response();
      zeroSerial.fillRange(22, 28, 0);
      expectError(
        () => decodeSearchResponse(zeroSerial),
        const ZeroSerialNumber(),
      );
      final unicastRouting = response();
      unicastRouting.setRange(28, 32, [192, 0, 2, 1]);
      expectError(
        () => decodeSearchResponse(unicastRouting),
        RoutingMulticastAddress(
          const KnxIpv4Address(192, 0, 2, 1),
        ),
      );
      return const Pass();
    })
    ..add('ref/rejects-missing-or-duplicate-required-dibs', (_) {
      final missingServices = response().sublist(0, 68);
      expectError(
        () => decodeSearchResponse(withLength(missingServices)),
        const MissingDib(2),
      );
      final duplicate = [...response(), 6, 2, 2, 1, 4, 1];
      expectError(
        () => decodeSearchResponse(withLength(duplicate)),
        const DuplicateDib(2),
      );
      return const Pass();
    })
    ..add('ref/accepts-unknown-dibs-but-requires-core-family', (_) {
      final unknown = [...response(), 4, 0x7f, 1, 2];
      expect(
        decodeSearchResponse(withLength(unknown)).friendlyName,
      ).toEqual('KNX Interface');
      final missingCore = response();
      missingCore[70] = 3;
      expectError(
        () => decodeSearchResponse(missingCore),
        const MissingCoreServiceFamily(),
      );
      return const Pass();
    })
    ..add('edge/encode-rejects-every-non-unicast-endpoint', (_) {
      for (final endpoint in [
        sock(0, 0, 0, 0, 3671),
        sock(255, 255, 255, 255, 3671),
        sock(224, 0, 0, 1, 3671),
        sock(239, 255, 255, 250, 3671),
        sock(192, 0, 2, 5, 0),
        sock(0, 0, 0, 0, 0),
      ]) {
        expectError(
          () => encodeSearchRequest(endpoint),
          InvalidResponseEndpoint(endpoint),
        );
      }
      // Loopback is unicast: accepted.
      expect(encodeSearchRequest(sock(127, 0, 0, 1, 3671)).length).toEqual(14);
      return const Pass();
    })
    ..add('edge/encode-echoes-octets-and-port', (_) {
      expect(
        encodeSearchRequest(sock(10, 1, 2, 3, 0x1234)),
      ).toEqual([6, 0x10, 0x02, 0x01, 0, 14, 8, 1, 10, 1, 2, 3, 0x12, 0x34]);
      expect(
        encodeSearchRequest(sock(192, 0, 2, 5, 0xffff)),
      ).toEqual([6, 0x10, 0x02, 0x01, 0, 14, 8, 1, 192, 0, 2, 5, 0xff, 0xff]);
      return const Pass();
    })
    ..add('edge/decode-length-gates', (_) {
      expectError(() => decodeSearchResponse([]), const DatagramTooShort(0));
      expectError(
        () => decodeSearchResponse(List.filled(15, 0)),
        const DatagramTooShort(15),
      );
      // 16 bytes passes the minimum gate, then fails the header check.
      expectError(
        () => decodeSearchResponse(List.filled(16, 0)),
        const HeaderLength(0),
      );
      expectError(
        () => decodeSearchResponse(List.filled(1025, 0)),
        const DatagramTooLarge(actual: 1025, maximum: 1024),
      );
      return const Pass();
    })
    ..add('edge/decode-header-gates', (_) {
      final badVersion = response();
      badVersion[1] = 0x11;
      expectError(
        () => decodeSearchResponse(badVersion),
        const ProtocolVersion(0x11),
      );
      final badService = response();
      badService[2] = 0x03;
      badService[3] = 0x04;
      expectError(
        () => decodeSearchResponse(badService),
        const ServiceType(0x0304),
      );
      return const Pass();
    })
    ..add('edge/decode-hpai-gates', (_) {
      final badLength = response();
      badLength[6] = 7;
      expectError(
        () => decodeSearchResponse(badLength),
        const HpaiLength(7),
      );
      for (final patch in [
        [0, 0, 0, 0],
        [255, 255, 255, 255],
        [224, 0, 23, 12],
      ]) {
        final badControl = response();
        badControl.setRange(8, 12, patch);
        expectError(
          () => decodeSearchResponse(badControl),
          InvalidControlEndpoint(
              sock(patch[0], patch[1], patch[2], patch[3], 3671)),
        );
      }
      final zeroPort = response();
      zeroPort[12] = 0;
      zeroPort[13] = 0;
      expectError(
        () => decodeSearchResponse(zeroPort),
        InvalidControlEndpoint(sock(192, 0, 2, 10, 0)),
      );
      return const Pass();
    })
    ..add('edge/decode-dib-walk-gates', (_) {
      // A trailing lone byte reports TruncatedDib, never DibLength.
      final lone = withLength([...response(), 9]);
      expectError(() => decodeSearchResponse(lone), const TruncatedDib());
      // A length byte below 2 reports DibLength at the walk.
      final tiny = response();
      tiny[68] = 1;
      expectError(
        () => decodeSearchResponse(tiny),
        const DibLength(dibType: 2, length: 1),
      );
      // A length overrunning the datagram reports DibLength at the walk.
      final overrun = response();
      overrun[68] = 7;
      expectError(
        () => decodeSearchResponse(overrun),
        const DibLength(dibType: 2, length: 7),
      );
      // Device Information must be exactly 54 bytes.
      final shortDevice = response();
      shortDevice[14] = 53;
      expectError(
        () => decodeSearchResponse(shortDevice),
        const DibLength(dibType: 1, length: 53),
      );
      // Service Families must be even-length.
      final oddFamilies = response();
      oddFamilies[68] = 5;
      expectError(
        () => decodeSearchResponse(oddFamilies),
        const DibLength(dibType: 2, length: 5),
      );
      return const Pass();
    })
    ..add('edge/decode-duplicate-asymmetry', (_) {
      // A second well-formed Device Information reports a duplicate.
      final deviceBytes = response().sublist(14, 68);
      final dupDevice = withLength([...response(), ...deviceBytes]);
      expectError(
        () => decodeSearchResponse(dupDevice),
        const DuplicateDib(1),
      );
      // A second MALFORMED Device Information reports its decode error:
      // Device Information decodes before the duplicate check.
      final badSecond = List<int>.of(deviceBytes)..fillRange(8, 14, 0);
      final dupMalformedDevice = withLength([...response(), ...badSecond]);
      expectError(
        () => decodeSearchResponse(dupMalformedDevice),
        const ZeroSerialNumber(),
      );
      // A second MALFORMED Service Families still reports a duplicate:
      // Service Families checks before decoding.
      final dupMalformedFamilies = withLength([...response(), 5, 2, 9, 9, 9]);
      expectError(
        () => decodeSearchResponse(dupMalformedFamilies),
        const DuplicateDib(2),
      );
      // Header plus HPAI plus Service Families (20 bytes: header plus
      // HPAI alone is 14 bytes, below the 16-byte gate) is missing
      // Device Information.
      final noDevice = withLength([
        ...response().sublist(0, 14),
        ...response().sublist(68, 74),
      ]);
      expectError(
        () => decodeSearchResponse(noDevice),
        const MissingDib(1),
      );
      return const Pass();
    })
    ..add('edge/decode-medium-and-name-gates', (_) {
      final badMedium = response();
      badMedium[16] = 0x09;
      expectError(
        () => decodeSearchResponse(badMedium),
        const UnsupportedMedium(0x09),
      );
      final controlByte = response();
      controlByte[38] = 0x7f;
      expectError(
        () => decodeSearchResponse(controlByte),
        const FriendlyName(),
      );
      final lowControl = response();
      lowControl[40] = 0x1f;
      expectError(
        () => decodeSearchResponse(lowControl),
        const FriendlyName(),
      );
      // Bytes after the first NUL must all be NUL.
      final dirtyTail = response();
      dirtyTail[52] = 0x41;
      expectError(
        () => decodeSearchResponse(dirtyTail),
        const FriendlyName(),
      );
      return const Pass();
    })
    ..add('edge/decode-routing-and-families-model', (_) {
      // Unspecified routing means "no routing address".
      final unspecified = response();
      unspecified.setRange(28, 32, [0, 0, 0, 0]);
      expect(
        decodeSearchResponse(unspecified).routingMulticastAddress == null,
      ).toBeTruthy();
      // Another multicast routing address survives verbatim.
      final otherMulticast = response();
      otherMulticast.setRange(28, 32, [239, 1, 2, 3]);
      expect(
        decodeSearchResponse(otherMulticast).routingMulticastAddress ==
            const KnxIpv4Address(239, 1, 2, 3),
      ).toBeTruthy();
      // Families sort by id, then version, and dedup.
      final shuffled = response().sublist(0, 68);
      final families = withLength([...shuffled, 8, 2, 4, 1, 2, 1, 2, 1]);
      final decoded = decodeSearchResponse(families).supportedServiceFamilies;
      const want = [
        SupportedServiceFamily(familyId: 2, version: 1),
        SupportedServiceFamily(familyId: 4, version: 1),
      ];
      expect(decoded.length == want.length).toBeTruthy();
      for (var i = 0; i < want.length; i++) {
        expect(decoded[i] == want[i]).toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/medium-codes-and-rendering', (_) {
      expect(
        (KnxMedium.fromCode(0x02) == KnxMedium.twistedPair) &&
            (KnxMedium.fromCode(0x04) == KnxMedium.powerLine) &&
            (KnxMedium.fromCode(0x10) == KnxMedium.radioFrequency) &&
            (KnxMedium.fromCode(0x20) == KnxMedium.internetProtocol),
      ).toBeTruthy();
      expect(KnxMedium.twistedPair.asString).toEqual('tp1');
      expect(KnxMedium.powerLine.asString).toEqual('pl110');
      expect(KnxMedium.radioFrequency.asString).toEqual('rf');
      expect(KnxMedium.internetProtocol.asString).toEqual('ip');
      expect(KnxMedium.twistedPair.asCode).toEqual(0x02);
      expect(KnxMedium.powerLine.asCode).toEqual(0x04);
      expect(KnxMedium.radioFrequency.asCode).toEqual(0x10);
      expect(KnxMedium.internetProtocol.asCode).toEqual(0x20);
      expectError(() => KnxMedium.fromCode(0x00), const UnsupportedMedium(0));
      expectError(
        () => KnxMedium.fromCode(0xff),
        const UnsupportedMedium(0xff),
      );
      return const Pass();
    })
    ..add('edge/address-rendering-and-predicates', (_) {
      expect(const KnxIpv4Address(192, 0, 2, 1).toString())
          .toEqual('192.0.2.1');
      expect(sock(192, 0, 2, 10, 3671).toString()).toEqual('192.0.2.10:3671');
      expect(knxnetIpDefaultPort).toEqual(3671);
      expect(
        knxnetIpSystemMulticast == const KnxIpv4Address(224, 0, 23, 12),
      ).toBeTruthy();
      expect(maxKnxnetIpDatagramBytes).toEqual(1024);
      expect(const KnxIpv4Address(0, 0, 0, 0).isUnspecified).toBeTruthy();
      expect(
        const KnxIpv4Address(255, 255, 255, 255).isBroadcast,
      ).toBeTruthy();
      expect(const KnxIpv4Address(224, 0, 0, 1).isMulticast).toBeTruthy();
      expect(const KnxIpv4Address(239, 255, 255, 250).isMulticast).toBeTruthy();
      expect(const KnxIpv4Address(223, 255, 255, 255).isMulticast).toBeFalsy();
      expect(const KnxIpv4Address(240, 0, 0, 0).isMulticast).toBeFalsy();
      expect(const KnxIpv4Address(192, 0, 2, 1).isMulticast).toBeFalsy();
      return const Pass();
    })
    ..add('edge/search-response-rendering', (_) {
      final decoded = decodeSearchResponse(response());
      expect(decoded.toString()).toEqual(
        'SearchResponse(tp1 @ 192.0.2.10:3671)',
      );
      // Individual-address boundaries: 0.0.0 and 15.15.255. The line
      // group masks 4 bits (`& 0x0f`), mirroring the source formula —
      // not the KNX-standard 3-bit split.
      final zero = response();
      zero[18] = 0;
      zero[19] = 0;
      expect(
        decodeSearchResponse(zero).individualAddressString(),
      ).toEqual('0.0.0');
      final max = response();
      max[18] = 0xff;
      max[19] = 0xff;
      expect(
        decodeSearchResponse(max).individualAddressString(),
      ).toEqual('15.15.255');
      // Project/installation nibble split.
      final split = response();
      split[20] = 0xab;
      split[21] = 0xcd;
      final decodedSplit = decodeSearchResponse(split);
      expect(decodedSplit.projectId).toEqual(0xabc);
      expect(decodedSplit.installationId).toEqual(0x0d);
      // Programming-mode reads bit 0 only.
      final progBit = response();
      progBit[17] = 0xfe;
      expect(decodeSearchResponse(progBit).programmingMode).toBeFalsy();
      return const Pass();
    })
    ..add('edge/all-error-messages-byte-exact', (_) {
      final cases = <KnxnetIpError, String>{
        InvalidResponseEndpoint(sock(1, 2, 3, 4, 5)):
            'KNXnet/IP response endpoint must be explicit unicast UDP/IPv4, got 1.2.3.4:5',
        const DatagramTooShort(3): 'KNXnet/IP datagram is too short: 3 bytes',
        const DatagramTooLarge(actual: 2000, maximum: 1024):
            'KNXnet/IP datagram is 2000 bytes, exceeding the 1024-byte limit',
        const HeaderLength(7): 'KNXnet/IP header length must be 6, got 7',
        const ProtocolVersion(0x11):
            'KNXnet/IP protocol version must be 0x10, got 0x11',
        const ServiceType(0x0201):
            'KNXnet/IP service type must be Search Response (0x0202), got 0x0201',
        const TotalLength(declared: 73, actual: 74):
            'KNXnet/IP total length declares 73 bytes but datagram contains 74',
        const HpaiLength(7): 'KNXnet/IP HPAI length must be 8, got 7',
        const HostProtocol(2):
            'KNXnet/IP HPAI host protocol must be UDP/IPv4 (1), got 2',
        InvalidControlEndpoint(sock(224, 0, 0, 1, 3671)):
            'KNXnet/IP Search Response contains invalid control endpoint 224.0.0.1:3671',
        const TruncatedDib(): 'KNXnet/IP DIB is truncated',
        const DibLength(dibType: 1, length: 53):
            'KNXnet/IP DIB type 1 has invalid length 53',
        const DuplicateDib(2): 'KNXnet/IP Search Response repeats DIB type 2',
        const MissingDib(2): 'KNXnet/IP Search Response is missing DIB type 2',
        const UnsupportedMedium(0x09): 'unsupported KNX medium code 0x09',
        const ZeroSerialNumber():
            'KNXnet/IP Device Information has an all-zero serial number',
        RoutingMulticastAddress(const KnxIpv4Address(192, 0, 2, 1)):
            'KNXnet/IP routing address must be multicast or unspecified, got 192.0.2.1',
        const FriendlyName():
            'KNXnet/IP friendly name contains embedded NUL or control bytes',
        const MissingCoreServiceFamily():
            'KNXnet/IP Search Response does not advertise the Core service family',
      };
      expect(cases.length).toEqual(19);
      for (final entry in cases.entries) {
        expect(entry.key.toString()).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/error-debug-names', (_) {
      final cases = <KnxnetIpError, String>{
        InvalidResponseEndpoint(sock(1, 2, 3, 4, 5)): 'InvalidResponseEndpoint',
        const DatagramTooShort(0): 'DatagramTooShort',
        const DatagramTooLarge(actual: 1, maximum: 2): 'DatagramTooLarge',
        const HeaderLength(0): 'HeaderLength',
        const ProtocolVersion(0): 'ProtocolVersion',
        const ServiceType(0): 'ServiceType',
        const TotalLength(declared: 1, actual: 2): 'TotalLength',
        const HpaiLength(0): 'HpaiLength',
        const HostProtocol(0): 'HostProtocol',
        InvalidControlEndpoint(sock(1, 2, 3, 4, 5)): 'InvalidControlEndpoint',
        const TruncatedDib(): 'TruncatedDib',
        const DibLength(dibType: 1, length: 2): 'DibLength',
        const DuplicateDib(1): 'DuplicateDib',
        const MissingDib(1): 'MissingDib',
        const UnsupportedMedium(0): 'UnsupportedMedium',
        const ZeroSerialNumber(): 'ZeroSerialNumber',
        RoutingMulticastAddress(const KnxIpv4Address(1, 2, 3, 4)):
            'RoutingMulticastAddress',
        const FriendlyName(): 'FriendlyName',
        const MissingCoreServiceFamily(): 'MissingCoreServiceFamily',
      };
      expect(cases.length).toEqual(19);
      for (final entry in cases.entries) {
        expect(entry.key.debugName).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/range-error-integer-boundaries', (_) {
      expectRangeError(() => KnxIpv4Address.checked(256, 0, 0, 0));
      expectRangeError(() => KnxIpv4Address.checked(0, 256, 0, 0));
      expectRangeError(() => KnxIpv4Address.checked(0, 0, 256, 0));
      expectRangeError(() => KnxIpv4Address.checked(0, 0, 0, 256));
      expectRangeError(() => KnxIpv4Address.checked(-1, 0, 0, 0));
      expectRangeError(() => KnxIpv4Address.checked(0, 0, 0, -1));
      expectRangeError(
        () => KnxSocketAddress.checked(
          const KnxIpv4Address(1, 2, 3, 4),
          65536,
        ),
      );
      expectRangeError(
        () => KnxSocketAddress.checked(
          const KnxIpv4Address(1, 2, 3, 4),
          -1,
        ),
      );
      expectRangeError(() => KnxMedium.fromCode(256));
      expectRangeError(() => KnxMedium.fromCode(-1));
      expectRangeError(
        () => SupportedServiceFamily.checked(familyId: 256, version: 0),
      );
      expectRangeError(
        () => SupportedServiceFamily.checked(familyId: 0, version: -1),
      );
      expectRangeError(() => decodeSearchResponse([256]));
      expectRangeError(() => decodeSearchResponse([-1]));
      // Boundary values survive.
      expect(
        KnxSocketAddress.checked(
          KnxIpv4Address.checked(255, 255, 255, 254),
          65535,
        ).toString(),
      ).toEqual('255.255.255.254:65535');
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(
        const KnxIpv4Address(1, 2, 3, 4) == const KnxIpv4Address(1, 2, 3, 4),
      ).toBeTruthy();
      expect(
        const KnxIpv4Address(1, 2, 3, 4) == const KnxIpv4Address(1, 2, 3, 5),
      ).toBeFalsy();
      expect(sock(1, 2, 3, 4, 5) == sock(1, 2, 3, 4, 5)).toBeTruthy();
      expect(sock(1, 2, 3, 4, 5) == sock(1, 2, 3, 4, 6)).toBeFalsy();
      expect(
        const SupportedServiceFamily(familyId: 2, version: 1) ==
            const SupportedServiceFamily(familyId: 2, version: 1),
      ).toBeTruthy();
      final first = decodeSearchResponse(response());
      final second = decodeSearchResponse(response());
      expect(first == second).toBeTruthy();
      expect(first.hashCode == second.hashCode).toBeTruthy();
      final renamed = response();
      renamed[38] = 0x4c; // 'L' instead of 'K'
      expect(first == decodeSearchResponse(renamed)).toBeFalsy();
      expect(first == 'not-a-response').toBeFalsy();
      // Serial/MAC byte mismatches take the element arms.
      final reSerial = response();
      reSerial[22] += 1;
      expect(first == decodeSearchResponse(reSerial)).toBeFalsy();
      final reMac = response();
      reMac[32] += 1;
      expect(first == decodeSearchResponse(reMac)).toBeFalsy();
      // Different-length lists take the length-mismatch arm.
      final shortSerial = SearchResponse(
        controlEndpoint: first.controlEndpoint,
        medium: first.medium,
        programmingMode: first.programmingMode,
        individualAddress: first.individualAddress,
        projectId: first.projectId,
        installationId: first.installationId,
        serialNumber: [1, 2, 3],
        routingMulticastAddress: first.routingMulticastAddress,
        macAddress: first.macAddress,
        friendlyName: first.friendlyName,
        supportedServiceFamilies: first.supportedServiceFamilies,
      );
      expect(first == shortSerial).toBeFalsy();
      expect(
        SupportedServiceFamily.checked(familyId: 2, version: 1) ==
            const SupportedServiceFamily(familyId: 2, version: 1),
      ).toBeTruthy();
      expect(const DatagramTooShort(1) == const DatagramTooShort(2))
          .toBeFalsy();
      expect(
        const DatagramTooLarge(actual: 5, maximum: 4) ==
            const DatagramTooLarge(actual: 5, maximum: 4),
      ).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
