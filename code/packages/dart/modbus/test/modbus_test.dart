/// Reference mirrors and edge census for `coding_adventures_modbus`.
///
/// The `ref/` group transcribes the eight Rust `#[test]`s one by one
/// (same vectors, same mutations, same assertions). The remaining groups
/// pin the request validation, every MBAP gate, the exception arms, the
/// byte-count minimum rule, every device identification gate, all 21
/// error messages byte-for-byte, the RangeError integer boundaries, and
/// the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_modbus/modbus.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Rust `request()` helper: holding table, start 0x6B, 3 registers.
ReadRegistersRequest request() =>
    ReadRegistersRequest.create(RegisterTable.holding, 0x006b, 3);

/// Throws unless [fn] raises the [ModbusError] equal to [want].
void expectError(void Function() fn, ModbusError want) {
  try {
    fn();
  } on ModbusError catch (e) {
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
    ..add('ref/encodes-read-holding-register-request', (_) {
      expect(encodeReadRequest(1, 0x11, request())).toEqual([
        0,
        1,
        0,
        0,
        0,
        6,
        0x11,
        0x03,
        0,
        0x6b,
        0,
        3,
      ]);
      return const Pass();
    })
    ..add('ref/decodes-matching-register-response', (_) {
      const bytes = [
        0, 1, 0, 0, 0, 9, 0x11, 0x03, 6, //
        0x02, 0x2b, 0x00, 0x00, 0x00, 0x64,
      ];
      expect(decodeReadResponse(bytes, 1, 0x11, request())).toEqual([
        0x022b,
        0,
        100,
      ]);
      return const Pass();
    })
    ..add('ref/rejects-invalid-ranges-before-encoding', (_) {
      expectError(
        () => ReadRegistersRequest.create(RegisterTable.input, 0, 0),
        const InvalidQuantity(0),
      );
      expectError(
        () => ReadRegistersRequest.create(
          RegisterTable.input,
          0xffff,
          2,
        ),
        const AddressRangeOverflow(startingAddress: 0xffff, quantity: 2),
      );
      return const Pass();
    })
    ..add('ref/reports-exception-response', (_) {
      final one = ReadRegistersRequest.create(RegisterTable.input, 0, 1);
      const bytes = [0, 7, 0, 0, 0, 3, 1, 0x84, 2];
      expectError(
        () => decodeReadResponse(bytes, 7, 1, one),
        const ModbusException(function: 0x04, code: 2),
      );
      const malformed = [0, 7, 0, 0, 0, 4, 1, 0x84, 2, 0];
      expectError(
        () => decodeReadResponse(malformed, 7, 1, one),
        const LengthMismatch(declared: 3, actual: 4),
      );
      return const Pass();
    })
    ..add('ref/rejects-cross-request-and-malformed-responses', (_) {
      final one = ReadRegistersRequest.create(RegisterTable.holding, 0, 1);
      const valid = [0, 1, 0, 0, 0, 5, 0x11, 0x03, 2, 0, 9];
      expectError(
        () => decodeReadResponse(valid, 2, 0x11, one),
        const TransactionId(expected: 2, actual: 1),
      );
      final badProtocol = List<int>.of(valid);
      badProtocol[3] = 1;
      expectError(
        () => decodeReadResponse(badProtocol, 1, 0x11, one),
        const ProtocolId(1),
      );
      final badLength = List<int>.of(valid);
      badLength[5] = 4;
      expectError(
        () => decodeReadResponse(badLength, 1, 0x11, one),
        const LengthMismatch(declared: 4, actual: 5),
      );
      final badCount = List<int>.of(valid);
      badCount[8] = 4;
      expectError(
        () => decodeReadResponse(badCount, 1, 0x11, one),
        const ByteCount(expected: 2, actual: 2),
      );
      return const Pass();
    })
    ..add('ref/encodes-basic-device-identification-request', (_) {
      expect(encodeReadDeviceIdentificationRequest(9, 0x11, 0)).toEqual([
        0,
        9,
        0,
        0,
        0,
        5,
        0x11,
        0x2b,
        0x0e,
        0x01,
        0,
      ]);
      expectError(
        () => encodeReadDeviceIdentificationRequest(9, 0x11, 3),
        const InvalidDeviceIdentificationObject(3),
      );
      return const Pass();
    })
    ..add('ref/decodes-correlated-device-identification-pages', (_) {
      const first = [
        0, 9, 0, 0, 0, 20, 0x11, 0x2b, 0x0e, 0x01, 0x81, 0xff, 2, 2, //
        0, 4, 65, 99, 109, 101, // Acme
        1, 4, 80, 77, 45, 49, // PM-1
      ];
      final page = decodeReadDeviceIdentificationResponse(first, 9, 0x11, 0);
      expect(
        page ==
            const DeviceIdentificationPage(
              conformityLevel: 0x81,
              moreFollows: true,
              nextObjectId: 2,
              objects: [
                DeviceIdentificationObject(objectId: 0, value: 'Acme'),
                DeviceIdentificationObject(objectId: 1, value: 'PM-1'),
              ],
            ),
      ).toBeTruthy();
      const finalPage = [
        0, 10, 0, 0, 0, 15, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        2, 5, 49, 46, 50, 46, 51, // 1.2.3
      ];
      final objects =
          decodeReadDeviceIdentificationResponse(finalPage, 10, 0x11, 2)
              .objects;
      expect(objects.length == 1).toBeTruthy();
      expect(
        objects[0] ==
            const DeviceIdentificationObject(objectId: 2, value: '1.2.3'),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-uncorrelated-or-malformed-device-identification', (_) {
      const valid = [
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101, // Acme
      ];
      final badMei = List<int>.of(valid);
      badMei[8] = 0x0d;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badMei, 9, 0x11, 0),
        const MeiType(0x0d),
      );
      final badNext = List<int>.of(valid);
      badNext[11] = 0xff;
      badNext[12] = 2;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badNext, 9, 0x11, 0),
        const NextObjectId(2),
      );
      final badObject = List<int>.of(valid);
      badObject[14] = 1;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badObject, 9, 0x11, 0),
        const DeviceIdentificationObjectId(expected: 0, actual: 1),
      );
      final badAscii = List<int>.of(valid);
      badAscii[16] = 0x0a;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badAscii, 9, 0x11, 0),
        const DeviceIdentificationObjectValue(
          objectId: 0,
          reason: 'value must contain printable ASCII bytes',
        ),
      );
      const exception = [0, 9, 0, 0, 0, 3, 0x11, 0xab, 1];
      expectError(
        () => decodeReadDeviceIdentificationResponse(exception, 9, 0x11, 0),
        const ModbusException(function: 0x2b, code: 1),
      );
      return const Pass();
    })
    ..add('edge/request-validation-boundaries', (_) {
      // Quantity 1 and 125 pass; 0 and 126 fail.
      expect(
        ReadRegistersRequest.create(RegisterTable.holding, 0, 1).quantity,
      ).toEqual(1);
      expect(
        ReadRegistersRequest.create(RegisterTable.input, 0, 125).quantity,
      ).toEqual(125);
      expectError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0, 126),
        const InvalidQuantity(126),
      );
      expectError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0, 0xffff),
        const InvalidQuantity(0xffff),
      );
      // The last register (start + qty - 1) must fit u16, exactly.
      expect(
        ReadRegistersRequest.create(
          RegisterTable.holding,
          0xffff,
          1,
        ).startingAddress,
      ).toEqual(0xffff);
      expect(
        ReadRegistersRequest.create(
          RegisterTable.holding,
          0xff9c,
          100,
        ).quantity,
      ).toEqual(100);
      expectError(
        () => ReadRegistersRequest.create(
          RegisterTable.holding,
          0xff9d,
          100,
        ),
        const AddressRangeOverflow(
          startingAddress: 0xff9d,
          quantity: 100,
        ),
      );
      // Quantity gate runs before the overflow gate.
      expectError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0xffff, 0),
        const InvalidQuantity(0),
      );
      // Unchecked mirrors the public struct fields: domain checks
      // skipped, integer bounds still enforced.
      final free = ReadRegistersRequest.unchecked(
        table: RegisterTable.holding,
        startingAddress: 0xffff,
        quantity: 0,
      );
      expect(free.quantity).toEqual(0);
      expect(encodeReadRequest(1, 1, free).length).toEqual(12);
      expectRangeError(
        () => ReadRegistersRequest.unchecked(
          table: RegisterTable.holding,
          startingAddress: 0x10000,
          quantity: 1,
        ),
      );
      expectRangeError(
        () => ReadRegistersRequest.unchecked(
          table: RegisterTable.holding,
          startingAddress: 0,
          quantity: -1,
        ),
      );
      return const Pass();
    })
    ..add('edge/encode-echoes-fields', (_) {
      final req = ReadRegistersRequest.create(RegisterTable.input, 0x1234, 125);
      expect(encodeReadRequest(0xabcd, 0x7f, req)).toEqual([
        0xab,
        0xcd,
        0,
        0,
        0,
        6,
        0x7f,
        0x04,
        0x12,
        0x34,
        0,
        125,
      ]);
      expect(encodeReadDeviceIdentificationRequest(0xffff, 0xff, 2)).toEqual([
        0xff,
        0xff,
        0,
        0,
        0,
        5,
        0xff,
        0x2b,
        0x0e,
        0x01,
        2,
      ]);
      expectError(
        () => encodeReadDeviceIdentificationRequest(0, 0, 0xff),
        const InvalidDeviceIdentificationObject(0xff),
      );
      return const Pass();
    })
    ..add('edge/decode-size-gates', (_) {
      expectError(
        () => decodeReadResponse([], 0, 0, request()),
        const AduTooShort(0),
      );
      expectError(
        () => decodeReadResponse(List.filled(8, 0), 0, 0, request()),
        const AduTooShort(8),
      );
      // 9 bytes passes the minimum gate, then fails the transaction gate.
      expectError(
        () => decodeReadResponse(List.filled(9, 1), 0x0202, 1, request()),
        const TransactionId(expected: 0x0202, actual: 0x0101),
      );
      expectError(
        () => decodeReadResponse(List.filled(261, 0), 0, 0, request()),
        const AduTooLarge(actual: 261, maximum: 260),
      );
      // The 260-byte ceiling itself passes the size gate (then fails
      // the transaction gate: wire tid 0x0101 vs expected 0x0202).
      expectError(
        () => decodeReadResponse(
          List.filled(260, 1),
          0x0202,
          1,
          request(),
        ),
        const TransactionId(expected: 0x0202, actual: 0x0101),
      );
      return const Pass();
    })
    ..add('edge/decode-mbap-correlation', (_) {
      const valid = [0, 1, 0, 0, 0, 5, 0x11, 0x03, 2, 0, 9];
      final one = ReadRegistersRequest.create(RegisterTable.holding, 0, 1);
      final badUnit = List<int>.of(valid);
      badUnit[6] = 0x12;
      expectError(
        () => decodeReadResponse(badUnit, 1, 0x11, one),
        const UnitId(expected: 0x11, actual: 0x12),
      );
      final badFunction = List<int>.of(valid);
      badFunction[7] = 0x04;
      expectError(
        () => decodeReadResponse(badFunction, 1, 0x11, one),
        const FunctionCode(expected: 0x03, actual: 0x04),
      );
      // Gate order: transaction beats protocol beats length beats unit
      // beats function.
      final allBad = List<int>.of(valid);
      allBad[1] = 2;
      allBad[3] = 1;
      allBad[5] = 4;
      allBad[6] = 0x12;
      allBad[7] = 0x04;
      expectError(
        () => decodeReadResponse(allBad, 1, 0x11, one),
        const TransactionId(expected: 1, actual: 2),
      );
      return const Pass();
    })
    ..add('edge/decode-exception-and-byte-count', (_) {
      final one = ReadRegistersRequest.create(RegisterTable.input, 0, 1);
      // Exception arm needs exactly 9 bytes; the length error reports
      // declared 3 against the trailing count.
      const longException = [0, 7, 0, 0, 0, 5, 1, 0x84, 2, 0, 0];
      expectError(
        () => decodeReadResponse(longException, 7, 1, one),
        const LengthMismatch(declared: 3, actual: 5),
      );
      // A wrong byte count reports the minimum of the count and the
      // trailing payload.
      const shortCount = [0, 1, 0, 0, 0, 5, 0x11, 0x04, 9, 0, 9];
      expectError(
        () => decodeReadResponse(shortCount, 1, 0x11, one),
        const ByteCount(expected: 2, actual: 2),
      );
      // Matching count but over-long frame still fails, with
      // equal expected/actual.
      const overLong = [0, 1, 0, 0, 0, 6, 0x11, 0x04, 2, 0, 9, 0xaa];
      expectError(
        () => decodeReadResponse(overLong, 1, 0x11, one),
        const ByteCount(expected: 2, actual: 2),
      );
      return const Pass();
    })
    ..add('edge/device-ident-precheck-and-size-gates', (_) {
      // The starting-object gate runs BEFORE the length gates.
      expectError(
        () => decodeReadDeviceIdentificationResponse([], 0, 0, 3),
        const InvalidDeviceIdentificationObject(3),
      );
      expectError(
        () => decodeReadDeviceIdentificationResponse([], 0, 0, 0),
        const AduTooShort(0),
      );
      expectError(
        () => decodeReadDeviceIdentificationResponse(
          List.filled(261, 0),
          0,
          0,
          0,
        ),
        const AduTooLarge(actual: 261, maximum: 260),
      );
      // The 14-byte second gate fires past a good function code.
      final short = [0, 9, 0, 0, 0, 7, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0];
      expectError(
        () => decodeReadDeviceIdentificationResponse(short, 9, 0x11, 0),
        const AduTooShort(13),
      );
      // Malformed exception frame on the device-ident path.
      const malformed = [0, 9, 0, 0, 0, 4, 0x11, 0xab, 1, 0];
      expectError(
        () => decodeReadDeviceIdentificationResponse(malformed, 9, 0x11, 0),
        const LengthMismatch(declared: 3, actual: 4),
      );
      final badFunction = [0, 9, 0, 0, 0, 3, 0x11, 0x03, 1];
      expectError(
        () => decodeReadDeviceIdentificationResponse(badFunction, 9, 0x11, 0),
        const FunctionCode(expected: 0x2b, actual: 0x03),
      );
      return const Pass();
    })
    ..add('edge/device-ident-header-gates', (_) {
      const valid = [
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101,
      ];
      final badCode = List<int>.of(valid);
      badCode[9] = 0x04;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badCode, 9, 0x11, 0),
        const ReadDeviceIdentificationCode(0x04),
      );
      for (final level in [0x00, 0x04, 0x80, 0x84, 0xff]) {
        final badLevel = List<int>.of(valid);
        badLevel[10] = level;
        expectError(
          () => decodeReadDeviceIdentificationResponse(badLevel, 9, 0x11, 0),
          ConformityLevel(level),
        );
      }
      // Every accepted conformity level parses.
      for (final level in [0x01, 0x02, 0x03, 0x81, 0x82, 0x83]) {
        final good = List<int>.of(valid);
        good[10] = level;
        expect(
          decodeReadDeviceIdentificationResponse(good, 9, 0x11, 0)
                  .conformityLevel ==
              level,
        ).toBeTruthy();
      }
      final badMore = List<int>.of(valid);
      badMore[11] = 0x01;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badMore, 9, 0x11, 0),
        const MoreFollows(0x01),
      );
      for (final count in [0, 4, 0xff]) {
        final badCount = List<int>.of(valid);
        badCount[13] = count;
        expectError(
          () => decodeReadDeviceIdentificationResponse(badCount, 9, 0x11, 0),
          DeviceIdentificationObjectCount(count),
        );
      }
      return const Pass();
    })
    ..add('edge/device-ident-object-loop', (_) {
      const valid = [
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101,
      ];
      // Truncated object header reports the ADU length.
      final truncHeader = [
        0,
        9,
        0,
        0,
        0,
        9,
        0x11,
        0x2b,
        0x0e,
        0x01,
        0x01,
        0,
        0,
        1,
        0
      ];
      expectError(
        () => decodeReadDeviceIdentificationResponse(truncHeader, 9, 0x11, 0),
        const AduTooShort(15),
      );
      // Zero and over-long values report the length reason.
      for (final length in [0, 129, 0xff]) {
        final badLength = List<int>.of(valid);
        badLength[15] = length;
        expectError(
          () => decodeReadDeviceIdentificationResponse(badLength, 9, 0x11, 0),
          const DeviceIdentificationObjectValue(
            objectId: 0,
            reason: 'length must be between 1 and 128 bytes',
          ),
        );
      }
      // A declared value overrunning the frame reports AduTooShort.
      final overrun = List<int>.of(valid);
      overrun[15] = 5;
      expectError(
        () => decodeReadDeviceIdentificationResponse(overrun, 9, 0x11, 0),
        const AduTooShort(20),
      );
      // Control bytes and DEL report the ASCII reason.
      for (final byte in [0x00, 0x1f, 0x7f, 0x80, 0xff]) {
        final badValue = List<int>.of(valid);
        badValue[16] = byte;
        expectError(
          () => decodeReadDeviceIdentificationResponse(badValue, 9, 0x11, 0),
          const DeviceIdentificationObjectValue(
            objectId: 0,
            reason: 'value must contain printable ASCII bytes',
          ),
        );
      }
      // Boundary bytes 0x20 and 0x7e parse.
      final edges = List<int>.of(valid);
      edges[16] = 0x20;
      edges[19] = 0x7e;
      expect(
        decodeReadDeviceIdentificationResponse(edges, 9, 0x11, 0)
            .objects[0]
            .value,
      ).toEqual(' cm~');
      // Trailing bytes report their count.
      final trailing = [...valid, 0xaa, 0xbb];
      trailing[4] = 0;
      trailing[5] = 16;
      expectError(
        () => decodeReadDeviceIdentificationResponse(trailing, 9, 0x11, 0),
        const DeviceIdentificationTrailingBytes(2),
      );
      return const Pass();
    })
    ..add('edge/device-ident-next-object-model', (_) {
      const valid = [
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101,
      ];
      // more=false demands Next Object ID 0.
      final badFinal = List<int>.of(valid);
      badFinal[12] = 1;
      expectError(
        () => decodeReadDeviceIdentificationResponse(badFinal, 9, 0x11, 0),
        const NextObjectId(1),
      );
      // more=true demands the post-walk id (0 + 1 object = 1).
      final goodMore = List<int>.of(valid);
      goodMore[11] = 0xff;
      goodMore[12] = 1;
      expect(
        decodeReadDeviceIdentificationResponse(goodMore, 9, 0x11, 0)
            .moreFollows,
      ).toBeTruthy();
      // more=true past the last basic object always fails.
      const last = [
        0, 10, 0, 0, 0, 15, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0xff, 3, 1, //
        2, 5, 49, 46, 50, 46, 51,
      ];
      expectError(
        () => decodeReadDeviceIdentificationResponse(last, 10, 0x11, 2),
        const NextObjectId(3),
      );
      return const Pass();
    })
    ..add('edge/all-error-messages-byte-exact', (_) {
      final cases = <ModbusError, String>{
        const InvalidQuantity(0):
            'Modbus read quantity must be between 1 and 125, got 0',
        const AddressRangeOverflow(startingAddress: 1, quantity: 2):
            'Modbus address range 1 + 2 registers exceeds u16',
        const AduTooShort(3): 'Modbus TCP ADU is too short: 3 bytes',
        const AduTooLarge(actual: 300, maximum: 260):
            'Modbus TCP ADU is 300 bytes, exceeding the 260-byte limit',
        const ProtocolId(1): 'Modbus TCP protocol id must be 0, got 1',
        const LengthMismatch(declared: 4, actual: 5):
            'Modbus TCP length declares 4 bytes but ADU contains 5',
        const TransactionId(expected: 1, actual: 2):
            'Modbus transaction id mismatch: expected 1, got 2',
        const UnitId(expected: 0x11, actual: 0x12):
            'Modbus unit id mismatch: expected 17, got 18',
        const FunctionCode(expected: 0x03, actual: 0x04):
            'Modbus function mismatch: expected 0x03, got 0x04',
        const ModbusException(function: 0x04, code: 2):
            'Modbus function 0x04 returned exception 0x02',
        const ByteCount(expected: 2, actual: 4):
            'Modbus register payload must contain 2 bytes, got 4',
        const InvalidDeviceIdentificationObject(3):
            'Modbus basic device identification object must be between 0x00 and 0x02, got 0x03',
        const MeiType(0x0d):
            'Modbus device identification MEI type must be 0x0e, got 0x0d',
        const ReadDeviceIdentificationCode(0x04):
            'Modbus Read Device ID code must be 0x01, got 0x04',
        const ConformityLevel(0x04):
            'Modbus device identification conformity level is invalid: 0x04',
        const MoreFollows(0x01):
            'Modbus device identification More Follows must be 0x00 or 0xff, got 0x01',
        const NextObjectId(2):
            'Modbus device identification Next Object ID is invalid: 0x02',
        const DeviceIdentificationObjectCount(4):
            'Modbus basic device identification page must contain between 1 and 3 objects, got 4',
        const DeviceIdentificationObjectId(expected: 0, actual: 1):
            'Modbus device identification object mismatch: expected 0x00, got 0x01',
        const DeviceIdentificationObjectValue(
          objectId: 0,
          reason: 'length must be between 1 and 128 bytes',
        ): 'Modbus device identification object 0x00 has invalid value: length must be between 1 and 128 bytes',
        const DeviceIdentificationTrailingBytes(2):
            'Modbus device identification response contains 2 trailing bytes',
      };
      expect(cases.length).toEqual(21);
      for (final entry in cases.entries) {
        expect(entry.key.toString()).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/error-debug-names', (_) {
      final cases = <ModbusError, String>{
        const InvalidQuantity(0): 'InvalidQuantity',
        const AddressRangeOverflow(startingAddress: 0, quantity: 0):
            'AddressRangeOverflow',
        const AduTooShort(0): 'AduTooShort',
        const AduTooLarge(actual: 0, maximum: 0): 'AduTooLarge',
        const ProtocolId(0): 'ProtocolId',
        const LengthMismatch(declared: 0, actual: 0): 'LengthMismatch',
        const TransactionId(expected: 0, actual: 0): 'TransactionId',
        const UnitId(expected: 0, actual: 0): 'UnitId',
        const FunctionCode(expected: 0, actual: 0): 'FunctionCode',
        const ModbusException(function: 0, code: 0): 'ModbusException',
        const ByteCount(expected: 0, actual: 0): 'ByteCount',
        const InvalidDeviceIdentificationObject(0):
            'InvalidDeviceIdentificationObject',
        const MeiType(0): 'MeiType',
        const ReadDeviceIdentificationCode(0): 'ReadDeviceIdentificationCode',
        const ConformityLevel(0): 'ConformityLevel',
        const MoreFollows(0): 'MoreFollows',
        const NextObjectId(0): 'NextObjectId',
        const DeviceIdentificationObjectCount(0):
            'DeviceIdentificationObjectCount',
        const DeviceIdentificationObjectId(expected: 0, actual: 0):
            'DeviceIdentificationObjectId',
        const DeviceIdentificationObjectValue(objectId: 0, reason: 'r'):
            'DeviceIdentificationObjectValue',
        const DeviceIdentificationTrailingBytes(0):
            'DeviceIdentificationTrailingBytes',
      };
      expect(cases.length).toEqual(21);
      for (final entry in cases.entries) {
        expect(entry.key.debugName).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/range-error-integer-boundaries', (_) {
      expectRangeError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0x10000, 1),
      );
      expectRangeError(
        () => ReadRegistersRequest.create(RegisterTable.holding, -1, 1),
      );
      expectRangeError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0, 0x10000),
      );
      expectRangeError(
        () => ReadRegistersRequest.create(RegisterTable.holding, 0, -1),
      );
      expectRangeError(() => encodeReadRequest(0x10000, 0, request()));
      expectRangeError(() => encodeReadRequest(0, 256, request()));
      expectRangeError(
        () => encodeReadDeviceIdentificationRequest(0, 0, 256),
      );
      expectRangeError(() => decodeReadResponse([0], 0x10000, 0, request()));
      expectRangeError(() => decodeReadResponse([0], 0, 256, request()));
      expectRangeError(() => decodeReadResponse([256], 0, 0, request()));
      expectRangeError(() => decodeReadResponse([-1], 0, 0, request()));
      expectRangeError(
        () => decodeReadDeviceIdentificationResponse([0], 0, 0, 256),
      );
      // Boundary values survive.
      expect(
        encodeReadRequest(
          0xffff,
          0xff,
          ReadRegistersRequest.create(
            RegisterTable.holding,
            0xffff,
            1,
          ),
        ).length,
      ).toEqual(12);
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(RegisterTable.holding.functionCode).toEqual(0x03);
      expect(RegisterTable.input.functionCode).toEqual(0x04);
      expect(RegisterTable.holding.asString).toEqual('holding');
      expect(RegisterTable.input.asString).toEqual('input');
      expect(modbusProtocolId).toEqual(0);
      expect(maxReadRegisters).toEqual(125);
      expect(maxAduBytes).toEqual(260);
      expect(readDeviceIdentificationFunction).toEqual(0x2b);
      expect(deviceIdentificationMeiType).toEqual(0x0e);
      expect(basicDeviceIdentificationCode).toEqual(0x01);
      expect(maxBasicDeviceIdentificationPages).toEqual(3);
      expect(maxDeviceIdentificationValueBytes).toEqual(128);
      expect(
        ReadRegistersRequest.create(RegisterTable.holding, 1, 2) ==
            ReadRegistersRequest.create(RegisterTable.holding, 1, 2),
      ).toBeTruthy();
      expect(
        ReadRegistersRequest.create(RegisterTable.holding, 1, 2) ==
            ReadRegistersRequest.create(RegisterTable.input, 1, 2),
      ).toBeFalsy();
      expect(
        const DeviceIdentificationObject(objectId: 0, value: 'a') ==
            const DeviceIdentificationObject(objectId: 0, value: 'a'),
      ).toBeTruthy();
      expect(
        const DeviceIdentificationObject(objectId: 0, value: 'a') ==
            const DeviceIdentificationObject(objectId: 0, value: 'b'),
      ).toBeFalsy();
      final page = decodeReadDeviceIdentificationResponse(const [
        0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
        0, 4, 65, 99, 109, 101,
      ], 9, 0x11, 0);
      expect(page == page).toBeTruthy();
      expect(page == 'not-a-page').toBeFalsy();
      final reqA = ReadRegistersRequest.create(RegisterTable.holding, 1, 2);
      final reqB = ReadRegistersRequest.create(RegisterTable.holding, 1, 2);
      expect(reqA.toString()).toEqual('ReadRegistersRequest(holding, 1, 2)');
      expect(reqA.hashCode == reqB.hashCode).toBeTruthy();
      const obj = DeviceIdentificationObject(objectId: 0, value: 'a');
      expect(obj.toString()).toEqual('DeviceIdentificationObject(0, a)');
      expect(obj.hashCode == obj.hashCode).toBeTruthy();
      expect(page.toString().startsWith('DeviceIdentificationPage('))
          .toBeTruthy();
      expect(page.hashCode == page.hashCode).toBeTruthy();
      expect(const InvalidQuantity(1) == const InvalidQuantity(2)).toBeFalsy();
      expect(
        const AddressRangeOverflow(startingAddress: 1, quantity: 2) ==
            const AddressRangeOverflow(startingAddress: 1, quantity: 2),
      ).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
