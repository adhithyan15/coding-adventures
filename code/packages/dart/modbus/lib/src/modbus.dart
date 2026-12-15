/// Bounded Modbus TCP request and response framing.
///
/// Transcribed from the Rust `modbus-protocol` crate: the same MBAP
/// encoding, the same correlation and payload gates in the same order,
/// and the same 21-variant error vocabulary with byte-exact messages.
library;

/// Crate version this lane mirrors.
const String modbusVersion = '0.1.0';

/// The only Modbus TCP protocol id.
const int modbusProtocolId = 0;

/// The maximum registers per read (125, so the payload fits one ADU).
const int maxReadRegisters = 125;

/// The maximum Modbus TCP ADU size in bytes.
const int maxAduBytes = 260;

/// The Read Device Identification function code (0x2B).
const int readDeviceIdentificationFunction = 0x2b;

/// The MEI type byte for Read Device Identification (0x0E).
const int deviceIdentificationMeiType = 0x0e;

/// The basic device identification read code (0x01).
const int basicDeviceIdentificationCode = 0x01;

/// The maximum basic device identification pages per session (3).
const int maxBasicDeviceIdentificationPages = 3;

/// The maximum device identification value size in bytes.
const int maxDeviceIdentificationValueBytes = 128;

const int _mbapPrefixBytes = 6;
const int _mbapHeaderBytes = 7;
const int _lastBasicDeviceIdentificationObject = 0x02;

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

/// The register table a read targets: holding (0x03) or input (0x04).
enum RegisterTable {
  holding,
  input;

  int get functionCode => switch (this) {
        RegisterTable.holding => 0x03,
        RegisterTable.input => 0x04,
      };

  String get asString => switch (this) {
        RegisterTable.holding => 'holding',
        RegisterTable.input => 'input',
      };
}

/// A validated holding/input register read: table, start, and count.
///
/// [ReadRegistersRequest.create] enforces the quantity range (1–125)
/// and the u16 address range like `ReadRegistersRequest::new`.
/// [ReadRegistersRequest.unchecked] mirrors the Rust public struct
/// fields for pre-validated values (integer bounds still enforced,
/// domain checks skipped).
final class ReadRegistersRequest {
  ReadRegistersRequest.unchecked({
    required this.table,
    required int startingAddress,
    required int quantity,
  })  : startingAddress = startingAddress,
        quantity = quantity {
    _checkU16(startingAddress, 'startingAddress');
    _checkU16(quantity, 'quantity');
  }

  factory ReadRegistersRequest.create(
    RegisterTable table,
    int startingAddress,
    int quantity,
  ) {
    _checkU16(startingAddress, 'startingAddress');
    _checkU16(quantity, 'quantity');
    if (quantity == 0 || quantity > maxReadRegisters) {
      throw InvalidQuantity(quantity);
    }
    // Mirrors `starting_address.checked_add(quantity - 1)`: the last
    // register must fit u16. Quantity is ≥ 1 here, so no underflow.
    if (startingAddress + quantity - 1 > 0xffff) {
      throw AddressRangeOverflow(
        startingAddress: startingAddress,
        quantity: quantity,
      );
    }
    return ReadRegistersRequest.unchecked(
      table: table,
      startingAddress: startingAddress,
      quantity: quantity,
    );
  }

  final RegisterTable table;
  final int startingAddress;
  final int quantity;

  @override
  bool operator ==(Object other) =>
      other is ReadRegistersRequest &&
      other.table == table &&
      other.startingAddress == startingAddress &&
      other.quantity == quantity;

  @override
  int get hashCode => Object.hash(table, startingAddress, quantity);

  @override
  String toString() =>
      'ReadRegistersRequest(${table.asString}, $startingAddress, $quantity)';
}

/// One device identification object: id plus printable-ASCII value.
final class DeviceIdentificationObject {
  const DeviceIdentificationObject({
    required this.objectId,
    required this.value,
  });

  final int objectId;
  final String value;

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationObject &&
      other.objectId == objectId &&
      other.value == value;

  @override
  int get hashCode => Object.hash(objectId, value);

  @override
  String toString() => 'DeviceIdentificationObject($objectId, $value)';
}

/// One correlated device identification page.
final class DeviceIdentificationPage {
  const DeviceIdentificationPage({
    required this.conformityLevel,
    required this.moreFollows,
    required this.nextObjectId,
    required this.objects,
  });

  final int conformityLevel;
  final bool moreFollows;
  final int nextObjectId;
  final List<DeviceIdentificationObject> objects;

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationPage &&
      other.conformityLevel == conformityLevel &&
      other.moreFollows == moreFollows &&
      other.nextObjectId == nextObjectId &&
      other.objects.length == objects.length &&
      [for (var i = 0; i < objects.length; i++) other.objects[i] == objects[i]]
          .every((equal) => equal);

  @override
  int get hashCode => Object.hash(
        conformityLevel,
        moreFollows,
        nextObjectId,
        Object.hashAll(objects),
      );

  @override
  String toString() =>
      'DeviceIdentificationPage($conformityLevel, $moreFollows, $nextObjectId, $objects)';
}

String _hex2(int byte) => byte.toRadixString(16).padLeft(2, '0');

/// Base of the 21-variant Modbus failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class ModbusError implements Exception {
  const ModbusError();

  String get debugName;
}

/// The read quantity was 0 or above 125.
final class InvalidQuantity extends ModbusError {
  const InvalidQuantity(this.quantity);

  final int quantity;

  @override
  String get debugName => 'InvalidQuantity';

  @override
  bool operator ==(Object other) =>
      other is InvalidQuantity && other.quantity == quantity;

  @override
  int get hashCode => quantity.hashCode;

  @override
  String toString() =>
      'Modbus read quantity must be between 1 and $maxReadRegisters, got $quantity';
}

/// Start + quantity - 1 overflowed u16.
final class AddressRangeOverflow extends ModbusError {
  const AddressRangeOverflow({
    required this.startingAddress,
    required this.quantity,
  });

  final int startingAddress;
  final int quantity;

  @override
  String get debugName => 'AddressRangeOverflow';

  @override
  bool operator ==(Object other) =>
      other is AddressRangeOverflow &&
      other.startingAddress == startingAddress &&
      other.quantity == quantity;

  @override
  int get hashCode => Object.hash(startingAddress, quantity);

  @override
  String toString() =>
      'Modbus address range $startingAddress + $quantity registers exceeds u16';
}

/// Fewer than 9 bytes arrived (or fewer than 14 past the function gate).
final class AduTooShort extends ModbusError {
  const AduTooShort(this.actual);

  final int actual;

  @override
  String get debugName => 'AduTooShort';

  @override
  bool operator ==(Object other) =>
      other is AduTooShort && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'Modbus TCP ADU is too short: $actual bytes';
}

/// More than 260 bytes arrived.
final class AduTooLarge extends ModbusError {
  const AduTooLarge({required this.actual, required this.maximum});

  final int actual;
  final int maximum;

  @override
  String get debugName => 'AduTooLarge';

  @override
  bool operator ==(Object other) =>
      other is AduTooLarge &&
      other.actual == actual &&
      other.maximum == maximum;

  @override
  int get hashCode => Object.hash(actual, maximum);

  @override
  String toString() =>
      'Modbus TCP ADU is $actual bytes, exceeding the $maximum-byte limit';
}

/// The protocol id was not 0.
final class ProtocolId extends ModbusError {
  const ProtocolId(this.actual);

  final int actual;

  @override
  String get debugName => 'ProtocolId';

  @override
  bool operator ==(Object other) =>
      other is ProtocolId && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() => 'Modbus TCP protocol id must be 0, got $actual';
}

/// The declared MBAP length did not equal the trailing byte count.
final class LengthMismatch extends ModbusError {
  const LengthMismatch({required this.declared, required this.actual});

  final int declared;
  final int actual;

  @override
  String get debugName => 'LengthMismatch';

  @override
  bool operator ==(Object other) =>
      other is LengthMismatch &&
      other.declared == declared &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(declared, actual);

  @override
  String toString() =>
      'Modbus TCP length declares $declared bytes but ADU contains $actual';
}

/// The transaction id did not match the request.
final class TransactionId extends ModbusError {
  const TransactionId({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'TransactionId';

  @override
  bool operator ==(Object other) =>
      other is TransactionId &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Modbus transaction id mismatch: expected $expected, got $actual';
}

/// The unit id did not match the request.
final class UnitId extends ModbusError {
  const UnitId({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'UnitId';

  @override
  bool operator ==(Object other) =>
      other is UnitId && other.expected == expected && other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Modbus unit id mismatch: expected $expected, got $actual';
}

/// The function code did not match the request.
final class FunctionCode extends ModbusError {
  const FunctionCode({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'FunctionCode';

  @override
  bool operator ==(Object other) =>
      other is FunctionCode &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Modbus function mismatch: expected 0x${_hex2(expected)}, got 0x${_hex2(actual)}';
}

/// The server returned an exception for the requested function.
final class ModbusException extends ModbusError {
  const ModbusException({required this.function, required this.code});

  final int function;
  final int code;

  @override
  String get debugName => 'ModbusException';

  @override
  bool operator ==(Object other) =>
      other is ModbusException &&
      other.function == function &&
      other.code == code;

  @override
  int get hashCode => Object.hash(function, code);

  @override
  String toString() =>
      'Modbus function 0x${_hex2(function)} returned exception 0x${_hex2(code)}';
}

/// The register payload length disagreed with the quantity.
final class ByteCount extends ModbusError {
  const ByteCount({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ByteCount';

  @override
  bool operator ==(Object other) =>
      other is ByteCount &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Modbus register payload must contain $expected bytes, got $actual';
}

/// A device identification object id fell outside 0x00–0x02.
final class InvalidDeviceIdentificationObject extends ModbusError {
  const InvalidDeviceIdentificationObject(this.objectId);

  final int objectId;

  @override
  String get debugName => 'InvalidDeviceIdentificationObject';

  @override
  bool operator ==(Object other) =>
      other is InvalidDeviceIdentificationObject && other.objectId == objectId;

  @override
  int get hashCode => objectId.hashCode;

  @override
  String toString() =>
      'Modbus basic device identification object must be between 0x00 and 0x02, got 0x${_hex2(objectId)}';
}

/// The MEI type byte was not 0x0E.
final class MeiType extends ModbusError {
  const MeiType(this.actual);

  final int actual;

  @override
  String get debugName => 'MeiType';

  @override
  bool operator ==(Object other) => other is MeiType && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus device identification MEI type must be 0x${_hex2(deviceIdentificationMeiType)}, got 0x${_hex2(actual)}';
}

/// The Read Device ID code was not 0x01.
final class ReadDeviceIdentificationCode extends ModbusError {
  const ReadDeviceIdentificationCode(this.actual);

  final int actual;

  @override
  String get debugName => 'ReadDeviceIdentificationCode';

  @override
  bool operator ==(Object other) =>
      other is ReadDeviceIdentificationCode && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus Read Device ID code must be 0x${_hex2(basicDeviceIdentificationCode)}, got 0x${_hex2(actual)}';
}

/// The conformity level was outside 0x01–0x03 and 0x81–0x83.
final class ConformityLevel extends ModbusError {
  const ConformityLevel(this.actual);

  final int actual;

  @override
  String get debugName => 'ConformityLevel';

  @override
  bool operator ==(Object other) =>
      other is ConformityLevel && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus device identification conformity level is invalid: 0x${_hex2(actual)}';
}

/// The More Follows byte was neither 0x00 nor 0xFF.
final class MoreFollows extends ModbusError {
  const MoreFollows(this.actual);

  final int actual;

  @override
  String get debugName => 'MoreFollows';

  @override
  bool operator ==(Object other) =>
      other is MoreFollows && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus device identification More Follows must be 0x00 or 0xff, got 0x${_hex2(actual)}';
}

/// The Next Object ID disagreed with the page walk.
final class NextObjectId extends ModbusError {
  const NextObjectId(this.actual);

  final int actual;

  @override
  String get debugName => 'NextObjectId';

  @override
  bool operator ==(Object other) =>
      other is NextObjectId && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus device identification Next Object ID is invalid: 0x${_hex2(actual)}';
}

/// The object count was 0 or above 3.
final class DeviceIdentificationObjectCount extends ModbusError {
  const DeviceIdentificationObjectCount(this.actual);

  final int actual;

  @override
  String get debugName => 'DeviceIdentificationObjectCount';

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationObjectCount && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus basic device identification page must contain between 1 and 3 objects, got $actual';
}

/// An object id broke the expected sequence.
final class DeviceIdentificationObjectId extends ModbusError {
  const DeviceIdentificationObjectId({
    required this.expected,
    required this.actual,
  });

  final int expected;
  final int actual;

  @override
  String get debugName => 'DeviceIdentificationObjectId';

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationObjectId &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Modbus device identification object mismatch: expected 0x${_hex2(expected)}, got 0x${_hex2(actual)}';
}

/// An object value failed the length or ASCII rule, with the reason.
final class DeviceIdentificationObjectValue extends ModbusError {
  const DeviceIdentificationObjectValue({
    required this.objectId,
    required this.reason,
  });

  final int objectId;
  final String reason;

  @override
  String get debugName => 'DeviceIdentificationObjectValue';

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationObjectValue &&
      other.objectId == objectId &&
      other.reason == reason;

  @override
  int get hashCode => Object.hash(objectId, reason);

  @override
  String toString() =>
      'Modbus device identification object 0x${_hex2(objectId)} has invalid value: $reason';
}

/// Bytes remained after the last object.
final class DeviceIdentificationTrailingBytes extends ModbusError {
  const DeviceIdentificationTrailingBytes(this.actual);

  final int actual;

  @override
  String get debugName => 'DeviceIdentificationTrailingBytes';

  @override
  bool operator ==(Object other) =>
      other is DeviceIdentificationTrailingBytes && other.actual == actual;

  @override
  int get hashCode => actual.hashCode;

  @override
  String toString() =>
      'Modbus device identification response contains $actual trailing bytes';
}

/// Renders the 12-byte MBAP read frame. Total, like the Rust
/// `encode_read_request`: the request carries its own validation.
List<int> encodeReadRequest(
  int transactionId,
  int unitId,
  ReadRegistersRequest request,
) {
  _checkU16(transactionId, 'transactionId');
  _checkByte(unitId, 'unitId');
  return [
    (transactionId >> 8) & 0xff,
    transactionId & 0xff,
    (modbusProtocolId >> 8) & 0xff,
    modbusProtocolId & 0xff,
    0,
    6,
    unitId,
    request.table.functionCode,
    (request.startingAddress >> 8) & 0xff,
    request.startingAddress & 0xff,
    (request.quantity >> 8) & 0xff,
    request.quantity & 0xff,
  ];
}

/// Renders the 11-byte basic device identification frame.
List<int> encodeReadDeviceIdentificationRequest(
  int transactionId,
  int unitId,
  int startingObjectId,
) {
  _checkU16(transactionId, 'transactionId');
  _checkByte(unitId, 'unitId');
  _checkByte(startingObjectId, 'startingObjectId');
  if (startingObjectId > _lastBasicDeviceIdentificationObject) {
    throw InvalidDeviceIdentificationObject(startingObjectId);
  }
  return [
    (transactionId >> 8) & 0xff,
    transactionId & 0xff,
    (modbusProtocolId >> 8) & 0xff,
    modbusProtocolId & 0xff,
    0,
    5,
    unitId,
    readDeviceIdentificationFunction,
    deviceIdentificationMeiType,
    basicDeviceIdentificationCode,
    startingObjectId,
  ];
}

/// Decodes one register read response against its request.
List<int> decodeReadResponse(
  List<int> bytes,
  int expectedTransactionId,
  int expectedUnitId,
  ReadRegistersRequest request,
) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  _checkU16(expectedTransactionId, 'expectedTransactionId');
  _checkByte(expectedUnitId, 'expectedUnitId');
  if (bytes.length < _mbapHeaderBytes + 2) {
    throw AduTooShort(bytes.length);
  }
  if (bytes.length > maxAduBytes) {
    throw AduTooLarge(actual: bytes.length, maximum: maxAduBytes);
  }

  final transactionId = (bytes[0] << 8) | bytes[1];
  if (transactionId != expectedTransactionId) {
    throw TransactionId(
      expected: expectedTransactionId,
      actual: transactionId,
    );
  }
  final protocolId = (bytes[2] << 8) | bytes[3];
  if (protocolId != modbusProtocolId) {
    throw ProtocolId(protocolId);
  }
  final declared = (bytes[4] << 8) | bytes[5];
  final actual = bytes.length - _mbapPrefixBytes;
  if (declared != actual) {
    throw LengthMismatch(declared: declared, actual: actual);
  }
  final unitId = bytes[6];
  if (unitId != expectedUnitId) {
    throw UnitId(expected: expectedUnitId, actual: unitId);
  }

  final expectedFunction = request.table.functionCode;
  final function = bytes[7];
  if (function == (expectedFunction | 0x80)) {
    if (bytes.length != _mbapHeaderBytes + 2) {
      throw LengthMismatch(
        declared: 3,
        actual: bytes.length - _mbapPrefixBytes,
      );
    }
    return throw ModbusException(
      function: expectedFunction,
      code: bytes[8],
    );
  }
  if (function != expectedFunction) {
    throw FunctionCode(expected: expectedFunction, actual: function);
  }

  final expectedBytes = request.quantity * 2;
  final byteCount = bytes[8];
  if (byteCount != expectedBytes ||
      bytes.length != _mbapHeaderBytes + 2 + byteCount) {
    // Mirrors `byte_count.min(len.saturating_sub(9))`: the 9-byte gate
    // above proves `remaining` is non-negative, so no clamp is needed.
    final remaining = bytes.length - (_mbapHeaderBytes + 2);
    throw ByteCount(
      expected: expectedBytes,
      actual: byteCount < remaining ? byteCount : remaining,
    );
  }
  final registers = <int>[];
  for (var i = 9; i < bytes.length; i += 2) {
    registers.add((bytes[i] << 8) | bytes[i + 1]);
  }
  return registers;
}

/// Decodes one correlated device identification page.
DeviceIdentificationPage decodeReadDeviceIdentificationResponse(
  List<int> bytes,
  int expectedTransactionId,
  int expectedUnitId,
  int expectedStartingObjectId,
) {
  for (final byte in bytes) {
    _checkByte(byte, 'bytes');
  }
  _checkU16(expectedTransactionId, 'expectedTransactionId');
  _checkByte(expectedUnitId, 'expectedUnitId');
  _checkByte(expectedStartingObjectId, 'expectedStartingObjectId');
  // The starting-object gate runs FIRST, before the length gates.
  if (expectedStartingObjectId > _lastBasicDeviceIdentificationObject) {
    throw InvalidDeviceIdentificationObject(expectedStartingObjectId);
  }
  if (bytes.length < _mbapHeaderBytes + 2) {
    throw AduTooShort(bytes.length);
  }
  if (bytes.length > maxAduBytes) {
    throw AduTooLarge(actual: bytes.length, maximum: maxAduBytes);
  }

  final transactionId = (bytes[0] << 8) | bytes[1];
  if (transactionId != expectedTransactionId) {
    throw TransactionId(
      expected: expectedTransactionId,
      actual: transactionId,
    );
  }
  final protocolId = (bytes[2] << 8) | bytes[3];
  if (protocolId != modbusProtocolId) {
    throw ProtocolId(protocolId);
  }
  final declared = (bytes[4] << 8) | bytes[5];
  final actual = bytes.length - _mbapPrefixBytes;
  if (declared != actual) {
    throw LengthMismatch(declared: declared, actual: actual);
  }
  final unitId = bytes[6];
  if (unitId != expectedUnitId) {
    throw UnitId(expected: expectedUnitId, actual: unitId);
  }

  final function = bytes[7];
  if (function == (readDeviceIdentificationFunction | 0x80)) {
    if (bytes.length != _mbapHeaderBytes + 2) {
      throw LengthMismatch(
        declared: 3,
        actual: bytes.length - _mbapPrefixBytes,
      );
    }
    return throw ModbusException(
      function: readDeviceIdentificationFunction,
      code: bytes[8],
    );
  }
  if (function != readDeviceIdentificationFunction) {
    throw FunctionCode(
      expected: readDeviceIdentificationFunction,
      actual: function,
    );
  }
  if (bytes.length < _mbapHeaderBytes + 7) {
    throw AduTooShort(bytes.length);
  }
  if (bytes[8] != deviceIdentificationMeiType) {
    throw MeiType(bytes[8]);
  }
  if (bytes[9] != basicDeviceIdentificationCode) {
    throw ReadDeviceIdentificationCode(bytes[9]);
  }
  final conformityLevel = bytes[10];
  if (!((conformityLevel >= 0x01 && conformityLevel <= 0x03) ||
      (conformityLevel >= 0x81 && conformityLevel <= 0x83))) {
    throw ConformityLevel(conformityLevel);
  }
  final bool moreFollows;
  if (bytes[11] == 0x00) {
    moreFollows = false;
  } else if (bytes[11] == 0xff) {
    moreFollows = true;
  } else {
    throw MoreFollows(bytes[11]);
  }
  final nextObjectId = bytes[12];
  final objectCount = bytes[13];
  if (objectCount == 0 || objectCount > 3) {
    throw DeviceIdentificationObjectCount(objectCount);
  }

  var cursor = _mbapHeaderBytes + 7;
  var expectedObjectId = expectedStartingObjectId;
  final objects = <DeviceIdentificationObject>[];
  for (var n = 0; n < objectCount; n++) {
    if (cursor + 2 > bytes.length) {
      throw AduTooShort(bytes.length);
    }
    final objectId = bytes[cursor];
    final valueLength = bytes[cursor + 1];
    cursor += 2;
    if (objectId != expectedObjectId) {
      throw DeviceIdentificationObjectId(
        expected: expectedObjectId,
        actual: objectId,
      );
    }
    if (valueLength == 0 || valueLength > maxDeviceIdentificationValueBytes) {
      throw DeviceIdentificationObjectValue(
        objectId: objectId,
        reason: 'length must be between 1 and 128 bytes',
      );
    }
    if (cursor + valueLength > bytes.length) {
      throw AduTooShort(bytes.length);
    }
    final valueBytes = bytes.sublist(cursor, cursor + valueLength);
    if (!valueBytes.every((byte) => byte >= 0x20 && byte <= 0x7e)) {
      throw DeviceIdentificationObjectValue(
        objectId: objectId,
        reason: 'value must contain printable ASCII bytes',
      );
    }
    objects.add(
      DeviceIdentificationObject(
        objectId: objectId,
        value: String.fromCharCodes(valueBytes),
      ),
    );
    cursor += valueLength;
    // Provably dead: expectedObjectId starts ≤ 2 (pre-checked) and at
    // most 3 objects increment it, so it never exceeds 5 — the Rust
    // `checked_add` cannot fail either. Kept to mirror the source.
    if (expectedObjectId + 1 > 0xff) {
      throw InvalidDeviceIdentificationObject(objectId);
    }
    expectedObjectId += 1;
  }
  if (cursor != bytes.length) {
    throw DeviceIdentificationTrailingBytes(bytes.length - cursor);
  }
  final int expectedNext;
  if (moreFollows) {
    if (expectedObjectId > _lastBasicDeviceIdentificationObject) {
      throw NextObjectId(nextObjectId);
    }
    expectedNext = expectedObjectId;
  } else {
    expectedNext = 0;
  }
  if (nextObjectId != expectedNext) {
    throw NextObjectId(nextObjectId);
  }

  return DeviceIdentificationPage(
    conformityLevel: conformityLevel,
    moreFollows: moreFollows,
    nextObjectId: nextObjectId,
    objects: objects,
  );
}
