/// Seeded properties for `coding_adventures_bacnet`, on the in-lane
/// `pbt` engine: Who-Is range and instance models, encode shape
/// invariants, decode totality over random bytes, mutation totality
/// with determinism, and the character-string content model.
library;

import 'dart:io';

import 'package:coding_adventures_bacnet/bacnet.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Who-Is range model.
bool modelValidRange(int low, int high) =>
    low <= high && high <= maxDeviceInstance;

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

/// Canonical verdict string for ack decode.
String verdictAck(List<int> bytes) {
  final request = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
  try {
    return 'ok:${decodeReadPropertyAck(bytes, request)}';
  } on BacnetError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

/// Canonical verdict string for I-Am decode.
String verdictIAm(List<int> bytes) {
  try {
    final decoded = decodeIAm(bytes);
    return 'ok:${decoded.deviceInstance}:${decoded.vendorId}';
  } on BacnetError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/who-is-range-matches-model', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xffffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffffff)),
      );
      assertProperty(
        gen,
        (t) {
          final low = t.$1.toInt();
          final high = t.$2.toInt();
          var threw = false;
          try {
            encodeWhoIs(WhoIsRange(lowLimit: low, highLimit: high));
          } on InvalidWhoIsRange {
            threw = true;
          }
          return threw == !modelValidRange(low, high);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21401)),
      );
      return const Pass();
    })
    ..add('props/encode-who-is-shape-invariants', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(maxDeviceInstance)),
        (v) {
          final high = v.toInt();
          final bytes = encodeWhoIs(
            WhoIsRange(lowLimit: 0, highLimit: high),
          );
          if (bytes[0] != 0x81 || bytes[1] != 0x0b) return false;
          if ((bytes[2] << 8) | bytes[3] != bytes.length) return false;
          if (bytes[4] != 1 || bytes[5] != 0) return false;
          return bytes[6] == 0x10 && bytes[7] == 0x08;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21402)),
      );
      return const Pass();
    })
    ..add('props/encode-read-property-shape-invariants', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xff)),
        Gen.integer(BigInt.zero, BigInt.from(maxDeviceInstance)),
        Gen.integer(BigInt.zero, BigInt.from(7)),
      );
      assertProperty(
        gen,
        (t) {
          final request = ReadPropertyRequest.create(
            t.$1.toInt(),
            t.$2.toInt(),
            DeviceProperty.all[t.$3.toInt()],
          );
          final bytes = encodeReadProperty(request);
          return bytes.length == 17 &&
              bytes[0] == 0x81 &&
              bytes[1] == 0x0a &&
              bytes[2] == 0 &&
              bytes[3] == 17 &&
              bytes[4] == 1 &&
              bytes[5] == 0x04 &&
              bytes[6] == 0x00 &&
              bytes[7] == 0x05 &&
              bytes[8] == request.invokeId &&
              bytes[9] == 12 &&
              bytes[10] == 0x0c;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21403)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-over-random-bytes', (_) {
      final request =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      assertProperty(
        Gen.bytes(0, 1600),
        (input) {
          try {
            decodeReadPropertyAck(input, request);
          } on BacnetError {
            // Expected: fail-closed.
          }
          try {
            decodeIAm(input);
          } on BacnetError {
            // Expected: fail-closed.
          }
          return true;
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21404)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      final request =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      final validAck = readPropertyAck(
        request,
        [0x75, 6, 0, 65, 72, 85, 45, 49],
      );
      final validIAm = [
        0x81, 0x0a, 0, 0x14, 1, 0, 0x10, 0, //
        0xc4, 0x02, 0, 0, 123, //
        0x22, 0x05, 0xc4, 0x91, 0x03, 0x21, 0x63,
      ];
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(1)),
        Gen.integer(BigInt.zero, BigInt.from(40)),
        Gen.u8(),
      );
      assertProperty(
        gen,
        (t) {
          final bytes = List<int>.of(t.$1.toInt() == 0 ? validAck : validIAm);
          final index = t.$2.toInt() % bytes.length;
          bytes[index] = t.$3.toInt();
          final first =
              t.$1.toInt() == 0 ? verdictAck(bytes) : verdictIAm(bytes);
          final second =
              t.$1.toInt() == 0 ? verdictAck(bytes) : verdictIAm(bytes);
          if (first != second) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21405)),
      );
      return const Pass();
    })
    ..add('props/character-string-content-model', (_) {
      final request =
          ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
      assertProperty(
        Gen.list(1, 8, Gen.u8()),
        (content) {
          final frame = readPropertyAck(
            request,
            [0x75, content.length + 1, 0, ...content],
          );
          final modelOk = content.every((byte) => byte >= 0x20 && byte <= 0x7e);
          try {
            final value = decodeReadPropertyAck(frame, request);
            return modelOk &&
                value ==
                    CharacterStringValue(
                      String.fromCharCodes(content),
                    );
          } on NonPrintableCharacter {
            return !modelOk;
          } on BacnetError {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21406)),
      );
      return const Pass();
    })
    ..add('props/property-id-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(7)),
        (v) {
          final property = DeviceProperty.all[v.toInt()];
          final request = ReadPropertyRequest.create(7, 123, property);
          final bytes = encodeReadProperty(request);
          // The property id is the last byte (all ids fit one byte).
          return bytes[bytes.length - 2] == 0x19 &&
              bytes[bytes.length - 1] == property.id;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21407)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
