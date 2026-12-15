/// Seeded properties for `coding_adventures_modbus`, on the in-lane
/// `pbt` engine: request-validation and encode-shape models, decode
/// totality over random bytes, truncation and mutation totality with
/// determinism, and the object-value ASCII model.
library;

import 'dart:io';

import 'package:coding_adventures_modbus/modbus.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The request-validation model: quantity 1–125, last register in u16.
bool modelValidRequest(int start, int qty) =>
    qty >= 1 && qty <= 125 && start + qty - 1 <= 0xffff;

/// Canonical verdict string for register decode.
String verdictRead(List<int> bytes) {
  final req = ReadRegistersRequest.create(RegisterTable.holding, 0, 1);
  try {
    final registers = decodeReadResponse(bytes, 1, 0x11, req);
    return 'ok:${registers.join(',')}';
  } on ModbusError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

/// Canonical verdict string for device-identification decode.
String verdictIdent(List<int> bytes) {
  try {
    final page = decodeReadDeviceIdentificationResponse(bytes, 9, 0x11, 0);
    return 'ok:${page.moreFollows}:${page.nextObjectId}:'
        '${page.objects.map((o) => '${o.objectId}=${o.value}').join(',')}';
  } on ModbusError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/request-validation-matches-model', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.boolean(),
      );
      assertProperty(
        gen,
        (t) {
          final start = t.$1.toInt();
          final qty = t.$2.toInt();
          final table = t.$3 ? RegisterTable.holding : RegisterTable.input;
          var threw = false;
          try {
            ReadRegistersRequest.create(table, start, qty);
          } on ModbusError {
            threw = true;
          }
          return threw == !modelValidRequest(start, qty);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21201)),
      );
      return const Pass();
    })
    ..add('props/encode-read-shape-invariants', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
      );
      assertProperty(
        gen,
        (t) {
          final tid = t.$1.toInt();
          final unit = t.$2.toInt();
          final start = t.$3.toInt();
          // Quantity 1 keeps every start valid (start + 0 fits u16).
          final req = ReadRegistersRequest.create(
            RegisterTable.holding,
            start,
            1,
          );
          final bytes = encodeReadRequest(tid, unit, req);
          return bytes.length == 12 &&
              bytes[0] == ((tid >> 8) & 0xff) &&
              bytes[1] == (tid & 0xff) &&
              bytes[2] == 0 &&
              bytes[3] == 0 &&
              bytes[4] == 0 &&
              bytes[5] == 6 &&
              bytes[6] == unit &&
              bytes[7] == 0x03 &&
              bytes[8] == ((start >> 8) & 0xff) &&
              bytes[9] == (start & 0xff) &&
              bytes[10] == 0 &&
              bytes[11] == 1;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21202)),
      );
      return const Pass();
    })
    ..add('props/encode-ident-gate-matches-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xff)),
        (v) {
          final id = v.toInt();
          var threw = false;
          try {
            encodeReadDeviceIdentificationRequest(9, 0x11, id);
          } on InvalidDeviceIdentificationObject {
            threw = true;
          }
          return threw == (id > 2);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21203)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-over-random-bytes', (_) {
      final req = ReadRegistersRequest.create(RegisterTable.input, 7, 2);
      assertProperty(
        Gen.bytes(0, 300),
        (input) {
          try {
            decodeReadResponse(input, 1, 0x11, req);
          } on ModbusError {
            // Expected: fail-closed.
          }
          try {
            decodeReadDeviceIdentificationResponse(input, 9, 0x11, 1);
          } on ModbusError {
            // Expected: fail-closed.
          }
          return true;
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21204)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      const valid = [
        0, 1, 0, 0, 0, 5, 0x11, 0x03, 2, 0, 9, //
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101,
      ];
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(valid.length - 1)),
        Gen.u8(),
      );
      assertProperty(
        gen,
        (t) {
          final read = valid.sublist(0, 11);
          final ident = valid.sublist(11);
          final index = t.$1.toInt();
          if (index < read.length) {
            read[index] = t.$2.toInt();
          } else {
            ident[index - read.length] = t.$2.toInt();
          }
          final first = '${verdictRead(read)}/${verdictIdent(ident)}';
          final second = '${verdictRead(read)}/${verdictIdent(ident)}';
          if (first != second) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21205)),
      );
      return const Pass();
    })
    ..add('props/object-value-ascii-model', (_) {
      assertProperty(
        Gen.list(1, 8, Gen.u8()),
        (value) {
          // A full frame around the hostile value.
          final frame = [
            0, 9, 0, 0, 0, 10 + value.length, 0x11, 0x2b, 0x0e, 0x01, //
            0x01, 0, 0, 1, 0, value.length, ...value,
          ];
          final modelOk = value.every((byte) => byte >= 0x20 && byte <= 0x7e);
          try {
            final page = decodeReadDeviceIdentificationResponse(
              frame,
              9,
              0x11,
              0,
            );
            return modelOk && page.objects[0].value.length == value.length;
          } on DeviceIdentificationObjectValue catch (e) {
            return !modelOk &&
                e.reason == 'value must contain printable ASCII bytes';
          } on ModbusError {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21206)),
      );
      return const Pass();
    })
    ..add('props/quantity-125-fits-one-adu', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xff9b)),
        (v) {
          // Any start ≤ 0xFF9B with quantity 125 keeps start + 124
          // inside u16, and the maximal response (9 + 250 bytes) fits
          // the 260-byte ADU ceiling.
          final start = v.toInt();
          final req = ReadRegistersRequest.create(
            RegisterTable.holding,
            start,
            125,
          );
          return req.quantity == 125 && 9 + 250 <= maxAduBytes;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21207)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
