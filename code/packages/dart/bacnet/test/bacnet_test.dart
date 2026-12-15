/// Reference mirrors and edge census for `coding_adventures_bacnet`.
///
/// The `ref/` group transcribes the nine Rust `#[test]`s one by one
/// (same vectors, same mutations, same assertions; the `iAm()` and
/// `readPropertyAck()` helpers are transcribed too). The remaining
/// groups pin Who-Is ranges, instance bounds, every BVLC/NPDU gate,
/// every APDU correlation gate, character-string rules, all 29 error
/// messages byte-for-byte, the RangeError integer boundaries, and the
/// value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_bacnet/bacnet.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Rust `i_am()` helper: direct I-Am for device 123.
List<int> iAm() => [
      0x81, 0x0a, 0x00, 0x14, 0x01, 0x00, 0x10, 0x00, //
      0xc4, 0x02, 0x00, 0x00, 0x7b, //
      0x22, 0x05, 0xc4, //
      0x91, 0x03, //
      0x21, 0x63,
    ];

List<int> contextUnsigned(int tag, int value) {
  final full = [
    (value >> 24) & 0xff,
    (value >> 16) & 0xff,
    (value >> 8) & 0xff,
    value & 0xff,
  ];
  var first = 3;
  for (var i = 0; i < 4; i++) {
    if (full[i] != 0) {
      first = i;
      break;
    }
  }
  final valueBytes = full.sublist(first);
  return [(tag << 4) | 0x08 | valueBytes.length, ...valueBytes];
}

/// The Rust `read_property_ack()` helper.
List<int> readPropertyAck(ReadPropertyRequest request, List<int> value) {
  final objectId = (8 << 22) | request.deviceInstance;
  final bytes = [
    0x81, 0x0a, 0, 0, 1, 0, 0x30, //
    request.invokeId, 12, 0x0c, //
    (objectId >> 24) & 0xff,
    (objectId >> 16) & 0xff,
    (objectId >> 8) & 0xff,
    objectId & 0xff, //
    ...contextUnsigned(1, request.property.id), //
    0x3e, ...value, 0x3f,
  ];
  bytes[2] = (bytes.length >> 8) & 0xff;
  bytes[3] = bytes.length & 0xff;
  return bytes;
}

List<int> ahu1() => [0x75, 6, 0, 65, 72, 85, 45, 49];

/// Throws unless [fn] raises the [BacnetError] equal to [want].
void expectError(void Function() fn, BacnetError want) {
  try {
    fn();
  } on BacnetError catch (e) {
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

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-local-broadcast-who-is', (_) {
      expect(encodeWhoIs(const WhoIsAll())).toEqual([
        0x81,
        0x0b,
        0,
        8,
        1,
        0,
        0x10,
        0x08,
      ]);
      return const Pass();
    })
    ..add('ref/encodes-bounded-who-is-range', (_) {
      expect(
        encodeWhoIs(const WhoIsRange(lowLimit: 1, highLimit: 0x010203)),
      ).toEqual([
        0x81,
        0x0b,
        0,
        14,
        1,
        0,
        0x10,
        0x08,
        0x09,
        1,
        0x1b,
        1,
        2,
        3,
      ]);
      expectError(
        () => encodeWhoIs(const WhoIsRange(lowLimit: 8, highLimit: 7)),
        const InvalidWhoIsRange(lowLimit: 8, highLimit: 7),
      );
      return const Pass();
    })
    ..add('ref/encodes-correlated-device-read-property', (_) {
      final request =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      expect(encodeReadProperty(request)).toEqual([
        0x81, 0x0a, 0, 17, 1, 0x04, 0, 0x05, 7, 12, 0x0c, //
        0x02, 0, 0, 123, 0x19, 77,
      ]);
      expectError(
        () => ReadPropertyRequest.create(
          1,
          maxDeviceInstance + 1,
          DeviceProperty.objectName,
        ),
        InvalidDeviceInstance(maxDeviceInstance + 1),
      );
      return const Pass();
    })
    ..add('ref/decodes-fixed-device-property-value-types', (_) {
      final name =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      expect(
        decodeReadPropertyAck(readPropertyAck(name, ahu1()), name) ==
            const CharacterStringValue('AHU-1'),
      ).toBeTruthy();
      final status =
          ReadPropertyRequest.create(8, 123, DeviceProperty.systemStatus);
      expect(
        decodeReadPropertyAck(
              readPropertyAck(status, [0x91, 2]),
              status,
            ) ==
            const EnumeratedValue(2),
      ).toBeTruthy();
      final version = ReadPropertyRequest.create(
        9,
        123,
        DeviceProperty.protocolVersion,
      );
      expect(
        decodeReadPropertyAck(
              readPropertyAck(version, [0x21, 1]),
              version,
            ) ==
            const UnsignedValue(1),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-uncorrelated-or-unsafe-property-values', (_) {
      final request =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      final wrongInvoke = readPropertyAck(request, ahu1());
      wrongInvoke[7] = 8;
      expectError(
        () => decodeReadPropertyAck(wrongInvoke, request),
        const InvokeId(expected: 7, actual: 8),
      );
      final replyExpectsReply = readPropertyAck(request, ahu1());
      replyExpectsReply[5] = 0x04;
      expectError(
        () => decodeReadPropertyAck(replyExpectsReply, request),
        const ReservedNpduControl(0x04),
      );
      final wrongProperty =
          ReadPropertyRequest.create(7, 123, DeviceProperty.modelName);
      expectError(
        () => decodeReadPropertyAck(
          readPropertyAck(wrongProperty, ahu1()),
          request,
        ),
        const PropertyIdentifier(expected: 77, actual: 70),
      );
      expectError(
        () => decodeReadPropertyAck(
          readPropertyAck(request, [0x75, 6, 5, 65, 72, 85, 45, 49]),
          request,
        ),
        const CharacterSet(5),
      );
      return const Pass();
    })
    ..add('ref/decodes-direct-i-am', (_) {
      expect(
        decodeIAm(iAm()) ==
            const IAmResponse(
              deviceInstance: 123,
              maxApduLengthAccepted: 1476,
              segmentationSupported: SegmentationSupport.noSegmentation,
              vendorId: 99,
              bvlcFunction: BvlcFunction.originalUnicastNpdu,
              forwardedFrom: null,
            ),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('ref/decodes-forwarded-i-am-origin', (_) {
      final bytes = iAm();
      bytes[1] = 0x04;
      final spliced = [
        ...bytes.sublist(0, 4),
        192,
        0,
        2,
        7,
        0xba,
        0xc0,
        ...bytes.sublist(4),
      ];
      spliced[2] = (spliced.length >> 8) & 0xff;
      spliced[3] = spliced.length & 0xff;
      final decoded = decodeIAm(spliced);
      expect(
        decoded.forwardedFrom ==
            BacnetSocketAddress.checked(
              BacnetIpv4Address.checked(192, 0, 2, 7),
              0xbac0,
            ),
      ).toBeTruthy();
      expect(
        decoded.bvlcFunction == BvlcFunction.forwardedNpdu,
      ).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-wrong-bvlc-npdu-and-service-fields', (_) {
      final badType = iAm();
      badType[0] = 0x82;
      expectError(
        () => decodeIAm(badType),
        const BvlcType(0x82),
      );
      final badLength = iAm();
      badLength[3] -= 1;
      expectError(
        () => decodeIAm(badLength),
        const BvlcLength(declared: 19, actual: 20),
      );
      final networkLayer = iAm();
      networkLayer[5] = 0x80;
      expectError(
        () => decodeIAm(networkLayer),
        const NetworkLayerMessage(),
      );
      final badService = iAm();
      badService[7] = 1;
      expectError(
        () => decodeIAm(badService),
        const ServiceChoice(1),
      );
      return const Pass();
    })
    ..add('ref/rejects-non-device-and-malformed-application-values', (_) {
      final nonDevice = iAm();
      nonDevice.setRange(9, 13, [0x00, 0x40, 0x00, 0x7b]);
      expectError(
        () => decodeIAm(nonDevice),
        const ObjectType(1),
      );
      final badSegmentation = iAm();
      badSegmentation[17] = 4;
      expectError(
        () => decodeIAm(badSegmentation),
        const InvalidSegmentation(4),
      );
      final trailing = [...iAm(), 0];
      trailing[2] = (trailing.length >> 8) & 0xff;
      trailing[3] = trailing.length & 0xff;
      expectError(
        () => decodeIAm(trailing),
        const TrailingBytes(1),
      );
      return const Pass();
    })
    ..add('edge/who-is-range-bounds', (_) {
      // Equal limits and the full span encode.
      expect(
        encodeWhoIs(const WhoIsRange(lowLimit: 0, highLimit: 0)).length,
      ).toEqual(12);
      expect(
        encodeWhoIs(
          WhoIsRange(lowLimit: 0, highLimit: maxDeviceInstance),
        ).length,
      ).toEqual(14);
      expectError(
        () => encodeWhoIs(
          WhoIsRange(lowLimit: 0, highLimit: maxDeviceInstance + 1),
        ),
        InvalidWhoIsRange(lowLimit: 0, highLimit: maxDeviceInstance + 1),
      );
      expectRangeError(
        () => encodeWhoIs(
          const WhoIsRange(lowLimit: 0, highLimit: 0x100000000),
        ),
      );
      expectRangeError(
        () => encodeWhoIs(const WhoIsRange(lowLimit: -1, highLimit: 0)),
      );
      return const Pass();
    })
    ..add('edge/instance-bounds-and-revalidation', (_) {
      expect(
        ReadPropertyRequest.create(
          1,
          maxDeviceInstance,
          DeviceProperty.objectName,
        ).deviceInstance,
      ).toEqual(maxDeviceInstance);
      // Unchecked requests skip construction checks; every entry
      // point re-validates.
      final free = ReadPropertyRequest.unchecked(
        invokeId: 1,
        deviceInstance: maxDeviceInstance + 1,
        property: DeviceProperty.objectName,
      );
      expectError(
        () => encodeReadProperty(free),
        InvalidDeviceInstance(maxDeviceInstance + 1),
      );
      expectError(
        () => decodeReadPropertyAck(iAm(), free),
        InvalidDeviceInstance(maxDeviceInstance + 1),
      );
      expectRangeError(
        () => ReadPropertyRequest.unchecked(
          invokeId: 256,
          deviceInstance: 0,
          property: DeviceProperty.objectName,
        ),
      );
      expectRangeError(
        () => ReadPropertyRequest.create(
          1,
          0x100000000,
          DeviceProperty.objectName,
        ),
      );
      return const Pass();
    })
    ..add('edge/size-gates', (_) {
      expectError(() => decodeIAm([]), const DatagramTooShort(0));
      expectError(
        () => decodeIAm(List.filled(7, 0)),
        const DatagramTooShort(7),
      );
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      expectError(
        () => decodeReadPropertyAck(List.filled(6, 0), one),
        const DatagramTooShort(6),
      );
      // Forwarded I-Am has its own 14-byte second gate.
      final shortForwarded = [
        0x81,
        0x04,
        0,
        13,
        192,
        0,
        2,
        7,
        0xba,
        0xc0,
        1,
        0,
        0x10,
      ];
      expectError(
        () => decodeIAm(shortForwarded),
        const DatagramTooShort(13),
      );
      expectError(
        () => decodeIAm(List.filled(1498, 0)),
        const DatagramTooLarge(actual: 1498, maximum: 1497),
      );
      expectError(
        () => decodeReadPropertyAck(List.filled(1498, 0), one),
        const DatagramTooLarge(actual: 1498, maximum: 1497),
      );
      return const Pass();
    })
    ..add('edge/bvlc-gates', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      final badType = readPropertyAck(one, ahu1());
      badType[0] = 0x80;
      expectError(
        () => decodeReadPropertyAck(badType, one),
        const BvlcType(0x80),
      );
      final badFunction = readPropertyAck(one, ahu1());
      badFunction[1] = 0x05;
      expectError(
        () => decodeReadPropertyAck(badFunction, one),
        const UnsupportedBvlcFunction(0x05),
      );
      // A property ack under a broadcast function reports the code.
      final broadcast = readPropertyAck(one, ahu1());
      broadcast[1] = 0x0b;
      expectError(
        () => decodeReadPropertyAck(broadcast, one),
        const UnsupportedBvlcFunction(0x0b),
      );
      final badLength = readPropertyAck(one, ahu1());
      badLength[3] += 1;
      expectError(
        () => decodeReadPropertyAck(badLength, one),
        BvlcLength(
          declared: badLength.length + 1,
          actual: badLength.length,
        ),
      );
      return const Pass();
    })
    ..add('edge/npdu-gates', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      // Missing version reports 0; wrong version reports itself.
      final missingVersion = [0x81, 0x04, 0, 10, 1, 2, 3, 4, 5, 6];
      expectError(
        () => decodeReadPropertyAck(missingVersion, one),
        const NpduVersion(0),
      );
      final badVersion = readPropertyAck(one, ahu1());
      badVersion[4] = 2;
      expectError(
        () => decodeReadPropertyAck(badVersion, one),
        const NpduVersion(2),
      );
      // Version present but control missing.
      final missingControl = [0x81, 0x04, 0, 11, 1, 2, 3, 4, 5, 6, 1];
      expectError(
        () => decodeReadPropertyAck(missingControl, one),
        const TruncatedNpduAddress(),
      );
      // Reserved bits 0x10 and 0x40.
      for (final bits in [0x10, 0x40, 0x50]) {
        final reserved = readPropertyAck(one, ahu1());
        reserved[5] = bits;
        expectError(
          () => decodeReadPropertyAck(reserved, one),
          ReservedNpduControl(bits),
        );
      }
      final networkLayer = readPropertyAck(one, ahu1());
      networkLayer[5] = 0x80;
      expectError(
        () => decodeReadPropertyAck(networkLayer, one),
        const NetworkLayerMessage(),
      );
      // Destination and source addresses skip cleanly.
      final vendorReq = ReadPropertyRequest.create(
        7,
        123,
        DeviceProperty.vendorIdentifier,
      );
      final routedVendor = [
        0x81, 0x0a, 0, 30, 1, 0x28, //
        0, 7, 2, 10, 11, 5, // dest: net 7, len 2, addr, hop 5
        0, 9, 1, 12, // src: net 9, len 1, addr
        0x30, 7, 12, //
        0x0c, 0x02, 0, 0, 123, 0x19, 120, 0x3e, 0x21, 1, 0x3f,
      ];
      expect(routedVendor.length).toEqual(30);
      expect(
        decodeReadPropertyAck(routedVendor, vendorReq) ==
            const UnsignedValue(1),
      ).toBeTruthy();
      // Truncated destination fields.
      final truncDest = [0x81, 0x0a, 0, 9, 1, 0x20, 0, 7, 2];
      expectError(
        () => decodeReadPropertyAck(truncDest, one),
        const TruncatedNpduAddress(),
      );
      // Destination address present but hop count missing.
      final truncHop = [0x81, 0x0a, 0, 10, 1, 0x20, 0, 7, 1, 10];
      expectError(
        () => decodeReadPropertyAck(truncHop, one),
        const TruncatedNpduAddress(),
      );
      return const Pass();
    })
    ..add('edge/apdu-correlation', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      // APDU missing entirely reports the 0xff sentinel.
      final noApdu = [0x81, 0x0a, 0, 12, 1, 0x08, 0, 0, 3, 7, 7, 7];
      expectError(
        () => decodeReadPropertyAck(noApdu, one),
        const ApduType(0xff),
      );
      final badApdu = readPropertyAck(one, ahu1());
      badApdu[6] = 0x00;
      expectError(
        () => decodeReadPropertyAck(badApdu, one),
        const ApduType(0x00),
      );
      // Invoke missing reports actual 0.
      final noInvoke = [0x81, 0x0a, 0, 7, 1, 0, 0x30];
      expectError(
        () => decodeReadPropertyAck(noInvoke, one),
        const InvokeId(expected: 7, actual: 0),
      );
      // Service missing reports 0xff.
      final noService = [0x81, 0x0a, 0, 8, 1, 0, 0x30, 7];
      expectError(
        () => decodeReadPropertyAck(noService, one),
        const ServiceChoice(0xff),
      );
      final badService = readPropertyAck(one, ahu1());
      badService[8] = 13;
      expectError(
        () => decodeReadPropertyAck(badService, one),
        const ServiceChoice(13),
      );
      // Non-Device object type on the ack path.
      final nonDevice = readPropertyAck(one, ahu1());
      nonDevice.setRange(10, 14, [0x00, 0x40, 0x00, 0x7b]);
      expectError(
        () => decodeReadPropertyAck(nonDevice, one),
        const ObjectType(1),
      );
      final wrongInstance = readPropertyAck(one, ahu1());
      wrongInstance[13] = 124;
      expectError(
        () => decodeReadPropertyAck(wrongInstance, one),
        const ObjectInstance(expected: 123, actual: 124),
      );
      return const Pass();
    })
    ..add('edge/context-tag-readers', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      // Object id header with a non-4 length reports the tag number.
      final badLen = readPropertyAck(one, ahu1());
      badLen[9] = 0x09;
      expectError(
        () => decodeReadPropertyAck(badLen, one),
        const ContextTag(expected: 0, actual: 0),
      );
      // Application (non-context) bit reports the tag number.
      final appBit = readPropertyAck(one, ahu1());
      appBit[9] = 0x04;
      expectError(
        () => decodeReadPropertyAck(appBit, one),
        const ContextTag(expected: 0, actual: 0),
      );
      // Wrong context tag number.
      final badTag = readPropertyAck(one, ahu1());
      badTag[9] = 0x1c;
      expectError(
        () => decodeReadPropertyAck(badTag, one),
        const ContextTag(expected: 0, actual: 1),
      );
      // Truncated object id value.
      final truncOid = readPropertyAck(one, ahu1()).sublist(0, 12);
      truncOid[2] = 0;
      truncOid[3] = 12;
      expectError(
        () => decodeReadPropertyAck(truncOid, one),
        const TruncatedApplicationValue(tag: 0),
      );
      // Property id with length 0 and 5.
      for (final header in [0x18, 0x1d]) {
        final badPropLen = readPropertyAck(one, ahu1());
        badPropLen[14] = header;
        expectError(
          () => decodeReadPropertyAck(badPropLen, one),
          InvalidApplicationLength(tag: 1, length: header & 0x07),
        );
      }
      // Truncated property id value.
      final truncProp = readPropertyAck(one, ahu1()).sublist(0, 15);
      truncProp[2] = 0;
      truncProp[3] = 15;
      expectError(
        () => decodeReadPropertyAck(truncProp, one),
        const TruncatedApplicationValue(tag: 1),
      );
      // Opening tag missing and mismatched.
      final noOpen = readPropertyAck(one, ahu1()).sublist(0, 16);
      noOpen[2] = 0;
      noOpen[3] = 16;
      expectError(
        () => decodeReadPropertyAck(noOpen, one),
        const OpeningTag(expected: 3, actual: 0xff),
      );
      final badOpen = readPropertyAck(one, ahu1());
      badOpen[16] = 0x2e;
      expectError(
        () => decodeReadPropertyAck(badOpen, one),
        const OpeningTag(expected: 3, actual: 2),
      );
      // Closing tag replaced by an opening tag: equal tag numbers,
      // still an error.
      final badClose = readPropertyAck(one, ahu1());
      badClose[badClose.length - 1] = 0x3e;
      expectError(
        () => decodeReadPropertyAck(badClose, one),
        const ClosingTag(expected: 3, actual: 3),
      );
      return const Pass();
    })
    ..add('edge/character-string-rules', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      List<int> ackWith(List<int> value) => readPropertyAck(one, value);
      // Context-bit-set header reports ApplicationTag.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x7c, 0, 65]), one),
        const ApplicationTag(expected: 7, actual: 7),
      );
      // Extended length (here the closing tag, 63) overruns the
      // frame.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x75]), one),
        const TruncatedApplicationValue(tag: 7),
      );
      // Lengths 0 and 1 report content length 0.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x70]), one),
        const CharacterStringLength(length: 0, maximum: 128),
      );
      expectError(
        () => decodeReadPropertyAck(ackWith([0x71, 0]), one),
        const CharacterStringLength(length: 0, maximum: 128),
      );
      // 130 content bytes exceed the ceiling.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x75, 131]), one),
        const CharacterStringLength(length: 130, maximum: 128),
      );
      // Declared value overruns the frame.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x75, 6, 0, 65]), one),
        const TruncatedApplicationValue(tag: 7),
      );
      // First non-printable byte is reported.
      expectError(
        () => decodeReadPropertyAck(ackWith([0x73, 0, 65, 0x7f]), one),
        const NonPrintableCharacter(0x7f),
      );
      // Header lengths 6 and 7 are literal, not extended.
      expect(
        decodeReadPropertyAck(
              ackWith([0x76, 0, 65, 66, 67, 68, 69]),
              one,
            ) ==
            const CharacterStringValue('ABCDE'),
      ).toBeTruthy();
      // Boundary bytes 0x20 and 0x7e parse.
      expect(
        decodeReadPropertyAck(ackWith([0x73, 0, 0x20, 0x7e]), one) ==
            const CharacterStringValue(' ~'),
      ).toBeTruthy();
      // The 128-byte ceiling parses exactly.
      final max = [0, ...List.filled(128, 0x41)];
      expect(
        decodeReadPropertyAck(ackWith([0x75, 129, ...max]), one) ==
            CharacterStringValue('A' * 128),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('edge/application-value-rules', (_) {
      final vendorReq = ReadPropertyRequest.create(
        11,
        123,
        DeviceProperty.vendorIdentifier,
      );
      // Wrong application tag for an unsigned property.
      final badTag = readPropertyAck(vendorReq, [0x91, 1]);
      expectError(
        () => decodeReadPropertyAck(badTag, vendorReq),
        const ApplicationTag(expected: 2, actual: 9),
      );
      // Unsigned lengths 0 and 5.
      for (final header in [0x20, 0x25]) {
        final badLen = readPropertyAck(vendorReq, [header, 1]);
        expectError(
          () => decodeReadPropertyAck(badLen, vendorReq),
          InvalidApplicationLength(tag: 2, length: header & 0x07),
        );
      }
      // Truncated unsigned value.
      final trunc = readPropertyAck(vendorReq, [0x24, 1, 2]);
      expectError(
        () => decodeReadPropertyAck(trunc, vendorReq),
        const TruncatedApplicationValue(tag: 2),
      );
      // A 2-byte value consumes the closing tag instead.
      final eatenClose = readPropertyAck(vendorReq, [0x22, 1]);
      expectError(
        () => decodeReadPropertyAck(eatenClose, vendorReq),
        const ClosingTag(expected: 3, actual: 0xff),
      );
      // Enumerated values accept the full u32 range.
      final statusReq =
          ReadPropertyRequest.create(8, 123, DeviceProperty.systemStatus);
      expect(
        decodeReadPropertyAck(
              readPropertyAck(statusReq, [0x94, 0xff, 0xff, 0xff, 0xff]),
              statusReq,
            ) ==
            const EnumeratedValue(4294967295),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('edge/i-am-application-values', (_) {
      // Missing APDU reports the 0 sentinel.
      final noApdu = [0x81, 0x0a, 0, 11, 1, 0x08, 0, 0, 2, 7, 7];
      expectError(() => decodeIAm(noApdu), const ApduType(0));
      // Missing service reports 0xff (source fields pad the frame
      // past the 8-byte minimum).
      final noService = [0x81, 0x0a, 0, 10, 1, 0x08, 0, 0, 0, 0x10];
      expectError(
        () => decodeIAm(noService),
        const ServiceChoice(0xff),
      );
      // Object id header must be exactly 0xC4.
      final badHeader = iAm();
      badHeader[8] = 0xc3;
      expectError(
        () => decodeIAm(badHeader),
        const ApplicationTag(expected: 12, actual: 12),
      );
      final badTag = iAm();
      badTag[8] = 0xd4;
      expectError(
        () => decodeIAm(badTag),
        const ApplicationTag(expected: 12, actual: 13),
      );
      // Max APDU past u16 overflows with the field name.
      final iamBytes = iAm();
      final bigApdu = [
        ...iamBytes.sublist(0, 13),
        0x24,
        1,
        0,
        0,
        0,
        ...iamBytes.sublist(16),
      ];
      bigApdu[3] += 2;
      expectError(
        () => decodeIAm(bigApdu),
        const UnsignedOverflow(field: 'max APDU length', value: 16777216),
      );
      // Vendor past u16 overflows with its field name.
      final bigVendor = [
        ...iamBytes.sublist(0, 18),
        0x24,
        0xff,
        0xff,
        0xff,
        0xff,
      ];
      bigVendor[3] += 3;
      expectError(
        () => decodeIAm(bigVendor),
        const UnsignedOverflow(field: 'vendor id', value: 4294967295),
      );
      // The u16 ceiling parses exactly.
      final maxApdu = iAm();
      maxApdu.setRange(13, 16, [0x22, 0xff, 0xff]);
      expect(decodeIAm(maxApdu).maxApduLengthAccepted).toEqual(0xffff);
      // Trailing beats bad segmentation (validated last).
      final trailingSeg = [...iAm(), 0];
      trailingSeg[3] += 1;
      trailingSeg[17] = 4;
      expectError(
        () => decodeIAm(trailingSeg),
        const TrailingBytes(1),
      );
      return const Pass();
    })
    ..add('edge/all-error-messages-byte-exact', (_) {
      final cases = <BacnetError, String>{
        const InvalidWhoIsRange(lowLimit: 8, highLimit: 7):
            'BACnet Who-Is range 8..=7 is invalid',
        const InvalidDeviceInstance(4194304):
            'BACnet Device instance 4194304 exceeds 4194303',
        const DatagramTooShort(3): 'BACnet/IP datagram is too short: 3 bytes',
        const DatagramTooLarge(actual: 2000, maximum: 1497):
            'BACnet/IP datagram is 2000 bytes, exceeding the 1497-byte limit',
        const BvlcType(0x82): 'BACnet/IP BVLC type must be 0x81, got 0x82',
        const UnsupportedBvlcFunction(0x05):
            'unsupported BACnet/IP BVLC function 0x05',
        const BvlcLength(declared: 19, actual: 20):
            'BACnet/IP BVLC length declares 19 bytes but datagram contains 20',
        const NpduVersion(2): 'BACnet NPDU version must be 1, got 2',
        const ReservedNpduControl(0x04):
            'BACnet NPDU control has reserved bits set: 0x04',
        const NetworkLayerMessage():
            'BACnet I-Am must be an application message',
        const TruncatedNpduAddress():
            'BACnet NPDU address fields are truncated',
        const ApduType(0xff): 'unexpected BACnet APDU type 0xff',
        const ServiceChoice(1): 'unexpected BACnet APDU service choice 1',
        const ApplicationTag(expected: 7, actual: 9):
            'BACnet application tag must be 7, got 9',
        const InvalidApplicationLength(tag: 1, length: 5):
            'BACnet application tag 1 has unsupported length 5',
        const TruncatedApplicationValue(tag: 7):
            'BACnet application tag 7 is truncated',
        const ObjectType(1):
            'BACnet I-Am object type must be Device (8), got 1',
        const UnsignedOverflow(field: 'vendor id', value: 70000):
            'BACnet vendor id value 70000 exceeds u16',
        const InvalidSegmentation(4): 'BACnet segmentation value 4 is invalid',
        const InvokeId(expected: 7, actual: 8):
            'BACnet invoke id mismatch: expected 7, got 8',
        const ObjectInstance(expected: 123, actual: 124):
            'BACnet Device instance mismatch: expected 123, got 124',
        const PropertyIdentifier(expected: 77, actual: 70):
            'BACnet property identifier mismatch: expected 77, got 70',
        const ContextTag(expected: 0, actual: 1):
            'BACnet context tag mismatch: expected 0, got 1',
        const OpeningTag(expected: 3, actual: 2):
            'BACnet opening tag mismatch: expected 3, got 2',
        const ClosingTag(expected: 3, actual: 2):
            'BACnet closing tag mismatch: expected 3, got 2',
        const CharacterSet(5):
            'BACnet character string must use ANSI X3.4 encoding 0, got 5',
        const CharacterStringLength(length: 0, maximum: 128):
            'BACnet character string length 0 is outside 1..=128 bytes',
        const NonPrintableCharacter(0x7f):
            'BACnet character string contains non-printable byte 0x7f',
        const TrailingBytes(1): 'BACnet I-Am contains 1 trailing bytes',
      };
      expect(cases.length).toEqual(29);
      for (final entry in cases.entries) {
        expect(entry.key.toString()).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/error-debug-names', (_) {
      final cases = <BacnetError, String>{
        const InvalidWhoIsRange(lowLimit: 0, highLimit: 0): 'InvalidWhoIsRange',
        const InvalidDeviceInstance(0): 'InvalidDeviceInstance',
        const DatagramTooShort(0): 'DatagramTooShort',
        const DatagramTooLarge(actual: 0, maximum: 0): 'DatagramTooLarge',
        const BvlcType(0): 'BvlcType',
        const UnsupportedBvlcFunction(0): 'UnsupportedBvlcFunction',
        const BvlcLength(declared: 0, actual: 0): 'BvlcLength',
        const NpduVersion(0): 'NpduVersion',
        const ReservedNpduControl(0): 'ReservedNpduControl',
        const NetworkLayerMessage(): 'NetworkLayerMessage',
        const TruncatedNpduAddress(): 'TruncatedNpduAddress',
        const ApduType(0): 'ApduType',
        const ServiceChoice(0): 'ServiceChoice',
        const ApplicationTag(expected: 0, actual: 0): 'ApplicationTag',
        const InvalidApplicationLength(tag: 0, length: 0):
            'InvalidApplicationLength',
        const TruncatedApplicationValue(tag: 0): 'TruncatedApplicationValue',
        const ObjectType(0): 'ObjectType',
        const UnsignedOverflow(field: 'f', value: 0): 'UnsignedOverflow',
        const InvalidSegmentation(0): 'InvalidSegmentation',
        const InvokeId(expected: 0, actual: 0): 'InvokeId',
        const ObjectInstance(expected: 0, actual: 0): 'ObjectInstance',
        const PropertyIdentifier(expected: 0, actual: 0): 'PropertyIdentifier',
        const ContextTag(expected: 0, actual: 0): 'ContextTag',
        const OpeningTag(expected: 0, actual: 0): 'OpeningTag',
        const ClosingTag(expected: 0, actual: 0): 'ClosingTag',
        const CharacterSet(0): 'CharacterSet',
        const CharacterStringLength(length: 0, maximum: 0):
            'CharacterStringLength',
        const NonPrintableCharacter(0): 'NonPrintableCharacter',
        const TrailingBytes(0): 'TrailingBytes',
      };
      expect(cases.length).toEqual(29);
      for (final entry in cases.entries) {
        expect(entry.key.debugName).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/range-error-integer-boundaries', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      expectRangeError(() => decodeReadPropertyAck([256], one));
      expectRangeError(() => decodeReadPropertyAck([-1], one));
      expectRangeError(() => decodeIAm([256]));
      expectRangeError(
        () => BacnetIpv4Address.checked(1, 2, 3, 256),
      );
      expectRangeError(
        () => BacnetSocketAddress.checked(
          const BacnetIpv4Address(1, 2, 3, 4),
          0x10000,
        ),
      );
      expect(
        BacnetSocketAddress.checked(
          BacnetIpv4Address.checked(255, 255, 255, 255),
          0xffff,
        ).toString(),
      ).toEqual('255.255.255.255:65535');
      return const Pass();
    })
    ..add('edge/header-missing-arms', (_) {
      final one = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      // Object id header missing.
      final noOidHeader = readPropertyAck(one, ahu1()).sublist(0, 9);
      noOidHeader[2] = 0;
      noOidHeader[3] = 9;
      expectError(
        () => decodeReadPropertyAck(noOidHeader, one),
        const TruncatedApplicationValue(tag: 0),
      );
      // Property id header missing.
      final noPropHeader = readPropertyAck(one, ahu1()).sublist(0, 14);
      noPropHeader[2] = 0;
      noPropHeader[3] = 14;
      expectError(
        () => decodeReadPropertyAck(noPropHeader, one),
        const TruncatedApplicationValue(tag: 1),
      );
      // Application header missing on the I-Am path.
      final noAppHeader = iAm().sublist(0, 13);
      noAppHeader[2] = 0;
      noAppHeader[3] = 13;
      expectError(
        () => decodeIAm(noAppHeader),
        const TruncatedApplicationValue(tag: 2),
      );
      // Trailing bytes on the ack path.
      final trailing = [...readPropertyAck(one, ahu1()), 0xaa];
      trailing[2] = (trailing.length >> 8) & 0xff;
      trailing[3] = trailing.length & 0xff;
      expectError(
        () => decodeReadPropertyAck(trailing, one),
        const TrailingBytes(1),
      );
      // Fewer than 3 bytes after a routed control byte.
      final noAddr = [0x81, 0x0a, 0, 8, 1, 0x20, 0, 7];
      expectError(
        () => decodeIAm(noAddr),
        const TruncatedNpduAddress(),
      );
      // Character-string header missing after the opening tag.
      final noCharHeader = readPropertyAck(one, ahu1()).sublist(0, 17);
      noCharHeader[2] = 0;
      noCharHeader[3] = 17;
      expectError(
        () => decodeReadPropertyAck(noCharHeader, one),
        const TruncatedApplicationValue(tag: 7),
      );
      // Extended length byte genuinely missing (frame ends at 0x75).
      final full = readPropertyAck(one, [0x75]);
      final noExt = full.sublist(0, full.length - 1);
      noExt[2] = (noExt.length >> 8) & 0xff;
      noExt[3] = noExt.length & 0xff;
      expectError(
        () => decodeReadPropertyAck(noExt, one),
        const TruncatedApplicationValue(tag: 7),
      );
      // I-Am object id header missing, then value truncated.
      final noIAmOidHeader = iAm().sublist(0, 8);
      noIAmOidHeader[2] = 0;
      noIAmOidHeader[3] = 8;
      expectError(
        () => decodeIAm(noIAmOidHeader),
        const TruncatedApplicationValue(tag: 12),
      );
      final truncOidValue = iAm().sublist(0, 11);
      truncOidValue[2] = 0;
      truncOidValue[3] = 11;
      expectError(
        () => decodeIAm(truncOidValue),
        const TruncatedApplicationValue(tag: 12),
      );
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(DeviceProperty.objectName.id).toEqual(77);
      expect(DeviceProperty.systemStatus.id).toEqual(112);
      expect(DeviceProperty.vendorIdentifier.id).toEqual(120);
      expect(DeviceProperty.protocolVersion.id).toEqual(98);
      expect(DeviceProperty.applicationSoftwareVersion.id).toEqual(12);
      expect(DeviceProperty.firmwareRevision.id).toEqual(44);
      expect(DeviceProperty.modelName.id).toEqual(70);
      expect(DeviceProperty.vendorName.id).toEqual(121);
      expect(DeviceProperty.objectName.asString).toEqual('object_name');
      expect(DeviceProperty.protocolVersion.asString)
          .toEqual('protocol_version');
      expect(DeviceProperty.systemStatus.asString).toEqual('system_status');
      expect(DeviceProperty.vendorIdentifier.asString)
          .toEqual('vendor_identifier');
      expect(DeviceProperty.vendorName.asString).toEqual('vendor_name');
      expect(DeviceProperty.applicationSoftwareVersion.asString)
          .toEqual('application_software_version');
      expect(DeviceProperty.firmwareRevision.asString)
          .toEqual('firmware_revision');
      expect(DeviceProperty.modelName.asString).toEqual('model_name');
      expect(DeviceProperty.all.length).toEqual(8);
      expect(
        DeviceProperty.all[0] == DeviceProperty.objectName &&
            DeviceProperty.all[7] == DeviceProperty.protocolVersion,
      ).toBeTruthy();
      expect(BvlcFunction.forwardedNpdu.code).toEqual(0x04);
      expect(BvlcFunction.originalUnicastNpdu.code).toEqual(0x0a);
      expect(BvlcFunction.originalBroadcastNpdu.code).toEqual(0x0b);
      expect(BvlcFunction.forwardedNpdu.asString).toEqual('forwarded_npdu');
      expect(BvlcFunction.originalUnicastNpdu.asString)
          .toEqual('original_unicast_npdu');
      expect(BvlcFunction.originalBroadcastNpdu.asString)
          .toEqual('original_broadcast_npdu');
      expect(SegmentationSupport.noSegmentation.asString)
          .toEqual('no_segmentation');
      expect(SegmentationSupport.segmentedBoth.asString)
          .toEqual('segmented_both');
      expect(SegmentationSupport.segmentedTransmit.asString)
          .toEqual('segmented_transmit');
      expect(SegmentationSupport.segmentedReceive.asString)
          .toEqual('segmented_receive');
      // All four segmentation values decode.
      for (final entry in {
        0: SegmentationSupport.segmentedBoth,
        1: SegmentationSupport.segmentedTransmit,
        2: SegmentationSupport.segmentedReceive,
        3: SegmentationSupport.noSegmentation,
      }.entries) {
        final seg = iAm();
        seg[17] = entry.key;
        expect(
          decodeIAm(seg).segmentationSupported == entry.value,
        ).toBeTruthy();
      }
      expect(
        const CharacterStringValue('a').hashCode ==
            const CharacterStringValue('a').hashCode,
      ).toBeTruthy();
      expect(bacnetIpDefaultPort).toEqual(0xbac0);
      expect(bacnetIpType).toEqual(0x81);
      expect(maxBacnetIpDatagramBytes).toEqual(1497);
      expect(maxDeviceInstance).toEqual(0x3fffff);
      expect(
        const BacnetIpv4Address(1, 2, 3, 4).toString(),
      ).toEqual('1.2.3.4');
      expect(
        BacnetSocketAddress.checked(
          const BacnetIpv4Address(192, 0, 2, 7),
          0xbac0,
        ).toString(),
      ).toEqual('192.0.2.7:47808');
      final reqA =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      final reqB =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      expect(reqA == reqB).toBeTruthy();
      expect(reqA.hashCode == reqB.hashCode).toBeTruthy();
      expect(reqA.toString()).toEqual(
        'ReadPropertyRequest(7, 123, object_name)',
      );
      expect(
        const WhoIsAll() == const WhoIsAll(),
      ).toBeTruthy();
      expect(const WhoIsAll().hashCode).toEqual(0);
      expect(const WhoIsAll().toString()).toEqual('WhoIsAll()');
      expect(
        const WhoIsRange(lowLimit: 1, highLimit: 2) ==
            const WhoIsRange(lowLimit: 1, highLimit: 2),
      ).toBeTruthy();
      expect(
        const WhoIsRange(lowLimit: 1, highLimit: 2).hashCode ==
            const WhoIsRange(lowLimit: 1, highLimit: 2).hashCode,
      ).toBeTruthy();
      expect(const WhoIsRange(lowLimit: 1, highLimit: 2).toString())
          .toEqual('WhoIsRange(1..=2)');
      expect(
        const EnumeratedValue(2).hashCode == const EnumeratedValue(2).hashCode,
      ).toBeTruthy();
      expect(const EnumeratedValue(2).toString()).toEqual('EnumeratedValue(2)');
      expect(
        const UnsignedValue(1).hashCode == const UnsignedValue(1).hashCode,
      ).toBeTruthy();
      expect(const UnsignedValue(1).toString()).toEqual('UnsignedValue(1)');
      expect(decodeIAm(iAm()).hashCode == decodeIAm(iAm()).hashCode)
          .toBeTruthy();
      expect(decodeIAm(iAm()).toString().startsWith('IAmResponse(123, 1476, '))
          .toBeTruthy();
      expect(
        const BacnetIpv4Address(1, 2, 3, 4).hashCode ==
            const BacnetIpv4Address(1, 2, 3, 4).hashCode,
      ).toBeTruthy();
      final sockA = BacnetSocketAddress.checked(
        const BacnetIpv4Address(1, 2, 3, 4),
        5,
      );
      final sockB = BacnetSocketAddress.checked(
        const BacnetIpv4Address(1, 2, 3, 4),
        5,
      );
      expect(sockA == sockB).toBeTruthy();
      expect(sockA.hashCode == sockB.hashCode).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
