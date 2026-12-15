/// Binary protocol framing and payload codecs for Board VM.
///
/// Transcribed from the Rust `board-vm-protocol` crate: the same
/// frame layout, the same COBS/CRC/ULEB128 algorithms, the same
/// payload codecs in the same field order, and the same 15-variant
/// error vocabulary with `toString` mirroring the Rust `Debug` text
/// (the source defines no `Display`).
///
/// Buffer model: the source writes into caller-provided slices and
/// reports [OutputTooSmall]; Dart lists grow, so the lane's encoders
/// return fresh lists and [OutputTooSmall] is never constructed
/// (kept for vocabulary fidelity). Borrowed slices and strings
/// become owned Dart values.
library;

import 'dart:convert';

/// Crate version this lane mirrors.
const String boardvmVersion = '0.1.0';

const int protocolVersion = 1;
const int frameCrcBytes = 2;

const int flagResponseRequired = 0x01;
const int flagIsResponse = 0x02;
const int flagIsErrorResponse = 0x04;
const int flagCompressedPayload = 0x08;
const int allowedV1Flags =
    flagResponseRequired | flagIsResponse | flagIsErrorResponse;

const int capProgramRamExec = 0x7001;
const int capProgramStore = 0x7002;
const int capTransportPipelining = 0x7003;

const int capFlagBytecodeCallable = 0x01;
const int capFlagProtocolFeature = 0x02;
const int capFlagBoardMetadata = 0x04;

const int runFlagResetVmBeforeRun = 0x01;
const int runFlagKeepHandlesAfterRun = 0x02;
const int runFlagBackgroundRun = 0x04;
const int allowedRunFlags =
    runFlagResetVmBeforeRun | runFlagKeepHandlesAfterRun | runFlagBackgroundRun;

const int bootStoreOnly = 0x00;
const int bootRunAtBoot = 0x01;
const int bootRunIfNoHost = 0x02;

const int noProgramId = 0xffff;
const int noBytecodeOffset = 0xffffffff;

const List<int> goldenHelloPayloadBvmV1 = [
  0x01,
  0x01,
  0x03,
  0x62,
  0x76,
  0x6d,
  0xCD,
  0xAB,
  0x34,
  0x12,
];
const List<int> goldenHelloRawFrameBvmV1 = [
  0x01,
  0x01,
  0x01,
  0x34,
  0x12,
  0x0A,
  0x01,
  0x01,
  0x03,
  0x62,
  0x76,
  0x6d,
  0xCD,
  0xAB,
  0x34,
  0x12,
  0x19,
  0x49,
];
const List<int> goldenHelloWireFrameBvmV1 = [
  0x13,
  0x01,
  0x01,
  0x01,
  0x34,
  0x12,
  0x0A,
  0x01,
  0x01,
  0x03,
  0x62,
  0x76,
  0x6d,
  0xCD,
  0xAB,
  0x34,
  0x12,
  0x19,
  0x49,
  0x00,
];
const List<int> goldenProgramBeginPayloadBvmV1 = [
  0x01,
  0x00,
  0x01,
  0x24,
  0x00,
  0x00,
  0x00,
  0xBE,
  0xBA,
  0xFE,
  0xCA,
];
const List<int> goldenRunBackgroundPayloadBvmV1 = [
  0x01,
  0x00,
  0x05,
  0xE8,
  0x03,
  0x00,
  0x00,
  0x00,
  0x00,
  0x00,
  0x00,
];

/// Base of the 15-variant protocol failure vocabulary. [toString]
/// mirrors the Rust `Debug` text byte-for-byte; [debugName] is the
/// variant name.
sealed class ProtocolError implements Exception {
  const ProtocolError();

  String get debugName;
}

/// The caller's output buffer was too small. Never constructed: Dart
/// encoders return grown lists.
final class OutputTooSmall extends ProtocolError {
  const OutputTooSmall();

  @override
  String get debugName => 'OutputTooSmall';

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'OutputTooSmall';
}

/// The input ended before the field did.
final class InputTooShort extends ProtocolError {
  const InputTooShort();

  @override
  String get debugName => 'InputTooShort';

  @override
  bool operator ==(Object other) => other is InputTooShort;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'InputTooShort';
}

/// A wire frame missed its zero terminator.
final class MissingTerminator extends ProtocolError {
  const MissingTerminator();

  @override
  String get debugName => 'MissingTerminator';

  @override
  bool operator ==(Object other) => other is MissingTerminator;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'MissingTerminator';
}

/// COBS structure was violated.
final class InvalidCobs extends ProtocolError {
  const InvalidCobs();

  @override
  String get debugName => 'InvalidCobs';

  @override
  bool operator ==(Object other) => other is InvalidCobs;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'InvalidCobs';
}

/// A ULEB128 ended mid-varint.
final class TruncatedUleb extends ProtocolError {
  const TruncatedUleb();

  @override
  String get debugName => 'TruncatedUleb';

  @override
  bool operator ==(Object other) => other is TruncatedUleb;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'TruncatedUleb';
}

/// A ULEB128 exceeded the u32 range.
final class UlebOverflow extends ProtocolError {
  const UlebOverflow();

  @override
  String get debugName => 'UlebOverflow';

  @override
  bool operator ==(Object other) => other is UlebOverflow;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'UlebOverflow';
}

/// A length exceeded the u32 range. Never constructed from live
/// inputs (it needs a 4 GiB buffer); kept for fidelity.
final class PayloadTooLarge extends ProtocolError {
  const PayloadTooLarge();

  @override
  String get debugName => 'PayloadTooLarge';

  @override
  bool operator ==(Object other) => other is PayloadTooLarge;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'PayloadTooLarge';
}

/// Declared and actual lengths disagreed.
final class PayloadLengthMismatch extends ProtocolError {
  const PayloadLengthMismatch();

  @override
  String get debugName => 'PayloadLengthMismatch';

  @override
  bool operator ==(Object other) => other is PayloadLengthMismatch;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'PayloadLengthMismatch';
}

/// The frame CRC did not verify.
final class BadCrc extends ProtocolError {
  const BadCrc();

  @override
  String get debugName => 'BadCrc';

  @override
  bool operator ==(Object other) => other is BadCrc;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'BadCrc';
}

/// A protocol version other than 1.
final class UnsupportedVersion extends ProtocolError {
  const UnsupportedVersion(this.value);

  final int value;

  @override
  String get debugName => 'UnsupportedVersion';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedVersion && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'UnsupportedVersion($value)';
}

/// Reserved flag bits were set (carries the offending bits).
final class ReservedFlags extends ProtocolError {
  const ReservedFlags(this.value);

  final int value;

  @override
  String get debugName => 'ReservedFlags';

  @override
  bool operator ==(Object other) =>
      other is ReservedFlags && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ReservedFlags($value)';
}

/// An unknown enum/tag value.
final class UnsupportedValue extends ProtocolError {
  const UnsupportedValue(this.value);

  final int value;

  @override
  String get debugName => 'UnsupportedValue';

  @override
  bool operator ==(Object other) =>
      other is UnsupportedValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'UnsupportedValue($value)';
}

/// A bool byte other than 0/1.
final class InvalidBool extends ProtocolError {
  const InvalidBool(this.value);

  final int value;

  @override
  String get debugName => 'InvalidBool';

  @override
  bool operator ==(Object other) =>
      other is InvalidBool && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'InvalidBool($value)';
}

/// A string field was not valid UTF-8.
final class InvalidUtf8 extends ProtocolError {
  const InvalidUtf8();

  @override
  String get debugName => 'InvalidUtf8';

  @override
  bool operator ==(Object other) => other is InvalidUtf8;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'InvalidUtf8';
}

/// Bytes remained after the payload.
final class TrailingBytes extends ProtocolError {
  const TrailingBytes();

  @override
  String get debugName => 'TrailingBytes';

  @override
  bool operator ==(Object other) => other is TrailingBytes;

  @override
  int get hashCode => 10;

  @override
  String toString() => 'TrailingBytes';
}

/// A protocol message type byte.
final class MessageType {
  const MessageType(this.value);

  static const MessageType hello = MessageType(0x01);
  static const MessageType helloAck = MessageType(0x02);
  static const MessageType capsQuery = MessageType(0x03);
  static const MessageType capsReport = MessageType(0x04);
  static const MessageType programBegin = MessageType(0x05);
  static const MessageType programChunk = MessageType(0x06);
  static const MessageType programEnd = MessageType(0x07);
  static const MessageType run = MessageType(0x08);
  static const MessageType runReport = MessageType(0x09);
  static const MessageType stop = MessageType(0x0A);
  static const MessageType resetVm = MessageType(0x0B);
  static const MessageType storeProgram = MessageType(0x0C);
  static const MessageType runStored = MessageType(0x0D);
  static const MessageType readState = MessageType(0x0E);
  static const MessageType stateReport = MessageType(0x0F);
  static const MessageType subscribe = MessageType(0x10);
  static const MessageType event = MessageType(0x11);
  static const MessageType log = MessageType(0x12);
  static const MessageType error = MessageType(0x13);
  static const MessageType ping = MessageType(0x14);
  static const MessageType pong = MessageType(0x15);
  static const MessageType bootloaderReboot = MessageType(0x16);

  final int value;

  bool get isVendorExtension => value >= 0x80;

  @override
  bool operator ==(Object other) =>
      other is MessageType && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'MessageType($value)';
}

/// A program image format.
enum ProgramFormat {
  bvmModule;

  int get asU8 => switch (this) {
        ProgramFormat.bvmModule => 0x01,
      };

  static ProgramFormat fromU8(int value) => switch (value) {
        0x01 => ProgramFormat.bvmModule,
        _ => throw UnsupportedValue(value),
      };
}

/// A program run status.
enum RunStatus {
  halted,
  running,
  stopped,
  budgetExceeded,
  faulted;

  int get asU8 => switch (this) {
        RunStatus.halted => 0x00,
        RunStatus.running => 0x01,
        RunStatus.stopped => 0x02,
        RunStatus.budgetExceeded => 0x03,
        RunStatus.faulted => 0x04,
      };

  static RunStatus fromU8(int value) => switch (value) {
        0x00 => RunStatus.halted,
        0x01 => RunStatus.running,
        0x02 => RunStatus.stopped,
        0x03 => RunStatus.budgetExceeded,
        0x04 => RunStatus.faulted,
        _ => throw UnsupportedValue(value),
      };
}

/// A typed stack/return value.
sealed class Value {
  const Value();
}

/// The unit value (tag 0x00).
final class ValueUnit extends Value {
  const ValueUnit();

  @override
  bool operator ==(Object other) => other is ValueUnit;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'Value.unit';
}

/// A bool value (tag 0x01).
final class ValueBool extends Value {
  const ValueBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is ValueBool && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.bool($value)';
}

/// A u8 value (tag 0x02).
final class ValueU8 extends Value {
  const ValueU8(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is ValueU8 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.u8($value)';
}

/// A u16 value (tag 0x03).
final class ValueU16 extends Value {
  const ValueU16(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is ValueU16 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.u16($value)';
}

/// A u32 value (tag 0x04).
final class ValueU32 extends Value {
  const ValueU32(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is ValueU32 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.u32($value)';
}

/// An i16 value (tag 0x05).
final class ValueI16 extends Value {
  const ValueI16(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is ValueI16 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.i16($value)';
}

/// A handle value (tag 0x06).
final class ValueHandle extends Value {
  const ValueHandle(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is ValueHandle && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.handle($value)';
}

/// A bytes value (tag 0x07).
final class ValueBytes extends Value {
  const ValueBytes(this.value);

  final List<int> value;

  @override
  bool operator ==(Object other) =>
      other is ValueBytes && _intsEqual(other.value, value);

  @override
  int get hashCode => Object.hashAll(value);

  @override
  String toString() => 'Value.bytes(${value.length} bytes)';
}

/// A string value (tag 0x08).
final class ValueString extends Value {
  const ValueString(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      other is ValueString && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Value.string($value)';
}

bool _intsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// One protocol frame: flags, type, request id, payload.
final class Frame {
  const Frame({
    required this.flags,
    required this.messageType,
    required this.requestId,
    required this.payload,
  });

  final int flags;
  final MessageType messageType;
  final int requestId;
  final List<int> payload;

  @override
  bool operator ==(Object other) =>
      other is Frame &&
      other.flags == flags &&
      other.messageType == messageType &&
      other.requestId == requestId &&
      _intsEqual(other.payload, payload);

  @override
  int get hashCode =>
      Object.hash(flags, messageType, requestId, Object.hashAll(payload));

  @override
  String toString() =>
      'Frame($messageType, req: $requestId, ${payload.length} bytes)';
}

/// A hello handshake.
final class Hello {
  const Hello({
    required this.minVersion,
    required this.maxVersion,
    required this.hostName,
    required this.hostNonce,
  });

  final int minVersion;
  final int maxVersion;
  final String hostName;
  final int hostNonce;

  @override
  bool operator ==(Object other) =>
      other is Hello &&
      other.minVersion == minVersion &&
      other.maxVersion == maxVersion &&
      other.hostName == hostName &&
      other.hostNonce == hostNonce;

  @override
  int get hashCode => Object.hash(minVersion, maxVersion, hostName, hostNonce);

  @override
  String toString() => 'Hello($hostName, $minVersion..$maxVersion)';
}

/// A hello acknowledgement.
final class HelloAck {
  const HelloAck({
    required this.selectedVersion,
    required this.boardName,
    required this.runtimeName,
    required this.hostNonce,
    required this.boardNonce,
    required this.maxFramePayload,
  });

  final int selectedVersion;
  final String boardName;
  final String runtimeName;
  final int hostNonce;
  final int boardNonce;
  final int maxFramePayload;

  @override
  bool operator ==(Object other) =>
      other is HelloAck &&
      other.selectedVersion == selectedVersion &&
      other.boardName == boardName &&
      other.runtimeName == runtimeName &&
      other.hostNonce == hostNonce &&
      other.boardNonce == boardNonce &&
      other.maxFramePayload == maxFramePayload;

  @override
  int get hashCode => Object.hash(selectedVersion, boardName, runtimeName,
      hostNonce, boardNonce, maxFramePayload);

  @override
  String toString() => 'HelloAck($boardName/$runtimeName)';
}

/// One capability descriptor.
final class CapabilityDescriptor {
  const CapabilityDescriptor({
    required this.id,
    required this.version,
    required this.flags,
    required this.name,
  });

  final int id;
  final int version;
  final int flags;
  final String name;

  @override
  bool operator ==(Object other) =>
      other is CapabilityDescriptor &&
      other.id == id &&
      other.version == version &&
      other.flags == flags &&
      other.name == name;

  @override
  int get hashCode => Object.hash(id, version, flags, name);

  @override
  String toString() => 'CapabilityDescriptor($name, $id)';
}

/// A capability-report header (entries stream after it).
final class CapsReportHeader {
  const CapsReportHeader({
    required this.boardId,
    required this.runtimeId,
    required this.maxProgramBytes,
    required this.maxStackValues,
    required this.maxHandles,
    required this.supportsStoreProgram,
    required this.capabilityCount,
  });

  final String boardId;
  final String runtimeId;
  final int maxProgramBytes;
  final int maxStackValues;
  final int maxHandles;
  final bool supportsStoreProgram;
  final int capabilityCount;

  @override
  bool operator ==(Object other) =>
      other is CapsReportHeader &&
      other.boardId == boardId &&
      other.runtimeId == runtimeId &&
      other.maxProgramBytes == maxProgramBytes &&
      other.maxStackValues == maxStackValues &&
      other.maxHandles == maxHandles &&
      other.supportsStoreProgram == supportsStoreProgram &&
      other.capabilityCount == capabilityCount;

  @override
  int get hashCode => Object.hash(
        boardId,
        runtimeId,
        maxProgramBytes,
        maxStackValues,
        maxHandles,
        supportsStoreProgram,
        capabilityCount,
      );

  @override
  String toString() => 'CapsReportHeader($boardId, $capabilityCount caps)';
}

/// A program upload opener.
final class ProgramBegin {
  const ProgramBegin({
    required this.programId,
    required this.format,
    required this.totalLen,
    required this.programCrc32,
  });

  final int programId;
  final ProgramFormat format;
  final int totalLen;
  final int programCrc32;

  @override
  bool operator ==(Object other) =>
      other is ProgramBegin &&
      other.programId == programId &&
      other.format == format &&
      other.totalLen == totalLen &&
      other.programCrc32 == programCrc32;

  @override
  int get hashCode => Object.hash(programId, format, totalLen, programCrc32);

  @override
  String toString() => 'ProgramBegin($programId, $totalLen bytes)';
}

/// One program byte chunk.
final class ProgramChunk {
  const ProgramChunk({
    required this.programId,
    required this.offset,
    required this.bytes,
  });

  final int programId;
  final int offset;
  final List<int> bytes;

  @override
  bool operator ==(Object other) =>
      other is ProgramChunk &&
      other.programId == programId &&
      other.offset == offset &&
      _intsEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hash(programId, offset, Object.hashAll(bytes));

  @override
  String toString() =>
      'ProgramChunk($programId @ $offset, ${bytes.length} bytes)';
}

/// A program upload closer.
final class ProgramEnd {
  const ProgramEnd({required this.programId});

  final int programId;

  @override
  bool operator ==(Object other) =>
      other is ProgramEnd && other.programId == programId;

  @override
  int get hashCode => programId.hashCode;

  @override
  String toString() => 'ProgramEnd($programId)';
}

/// A run request.
final class RunRequest {
  const RunRequest({
    required this.programId,
    required this.flags,
    required this.instructionBudget,
    required this.timeBudgetMs,
  });

  final int programId;
  final int flags;
  final int instructionBudget;
  final int timeBudgetMs;

  @override
  bool operator ==(Object other) =>
      other is RunRequest &&
      other.programId == programId &&
      other.flags == flags &&
      other.instructionBudget == instructionBudget &&
      other.timeBudgetMs == timeBudgetMs;

  @override
  int get hashCode =>
      Object.hash(programId, flags, instructionBudget, timeBudgetMs);

  @override
  String toString() => 'RunRequest($programId, flags: $flags)';
}

/// A run-report header (returns stream after it).
final class RunReportHeader {
  const RunReportHeader({
    required this.programId,
    required this.status,
    required this.instructionsExecuted,
    required this.elapsedMs,
    required this.stackDepth,
    required this.openHandles,
    required this.returnCount,
  });

  final int programId;
  final RunStatus status;
  final int instructionsExecuted;
  final int elapsedMs;
  final int stackDepth;
  final int openHandles;
  final int returnCount;

  @override
  bool operator ==(Object other) =>
      other is RunReportHeader &&
      other.programId == programId &&
      other.status == status &&
      other.instructionsExecuted == instructionsExecuted &&
      other.elapsedMs == elapsedMs &&
      other.stackDepth == stackDepth &&
      other.openHandles == openHandles &&
      other.returnCount == returnCount;

  @override
  int get hashCode => Object.hash(
        programId,
        status,
        instructionsExecuted,
        elapsedMs,
        stackDepth,
        openHandles,
        returnCount,
      );

  @override
  String toString() => 'RunReportHeader($programId, $status)';
}

/// A store-program request.
final class StoreProgram {
  const StoreProgram({
    required this.programId,
    required this.slot,
    required this.bootPolicy,
  });

  final int programId;
  final int slot;
  final int bootPolicy;

  @override
  bool operator ==(Object other) =>
      other is StoreProgram &&
      other.programId == programId &&
      other.slot == slot &&
      other.bootPolicy == bootPolicy;

  @override
  int get hashCode => Object.hash(programId, slot, bootPolicy);

  @override
  String toString() => 'StoreProgram($programId, slot $slot)';
}

/// An error payload.
final class ErrorPayload {
  const ErrorPayload({
    required this.code,
    required this.requestId,
    required this.programId,
    required this.bytecodeOffset,
    required this.message,
  });

  final int code;
  final int requestId;
  final int programId;
  final int bytecodeOffset;
  final String message;

  @override
  bool operator ==(Object other) =>
      other is ErrorPayload &&
      other.code == code &&
      other.requestId == requestId &&
      other.programId == programId &&
      other.bytecodeOffset == bytecodeOffset &&
      other.message == message;

  @override
  int get hashCode =>
      Object.hash(code, requestId, programId, bytecodeOffset, message);

  @override
  String toString() => 'ErrorPayload($code, $message)';
}

/// A ping nonce.
final class Ping {
  const Ping({required this.nonce});

  final int nonce;

  @override
  bool operator ==(Object other) => other is Ping && other.nonce == nonce;

  @override
  int get hashCode => nonce.hashCode;

  @override
  String toString() => 'Ping($nonce)';
}

/// A pong nonce.
final class Pong {
  const Pong({required this.nonce});

  final int nonce;

  @override
  bool operator ==(Object other) => other is Pong && other.nonce == nonce;

  @override
  int get hashCode => nonce.hashCode;

  @override
  String toString() => 'Pong($nonce)';
}

/// The public scalar encoder: little-endian ints, bools, ULEB128,
/// strings, values. Grows its own buffer; integer writers throw
/// [RangeError] outside their Rust type's range.
final class BoardEncoder {
  BoardEncoder() : _out = <int>[];

  final List<int> _out;

  int get length => _out.length;
  bool get isEmpty => _out.isEmpty;
  List<int> asSlice() => _out.toList();

  void writeU8(int value) {
    _checkU8(value);
    _out.add(value);
  }

  void writeBool(bool value) {
    writeU8(value ? 1 : 0);
  }

  void writeU16(int value) {
    _checkU16(value);
    _out
      ..add(value & 0xff)
      ..add((value >> 8) & 0xff);
  }

  void writeU32(int value) {
    _checkU32(value);
    _out
      ..add(value & 0xff)
      ..add((value >> 8) & 0xff)
      ..add((value >> 16) & 0xff)
      ..add((value >> 24) & 0xff);
  }

  void writeI16(int value) {
    if (value < -32768 || value > 32767) {
      throw RangeError('i16 value $value out of range');
    }
    final biased = value & 0xffff;
    _out
      ..add(biased & 0xff)
      ..add((biased >> 8) & 0xff);
  }

  void writeUleb128(int value) {
    if (value < 0 || value > 0xffffffff) {
      throw RangeError('uleb128 value $value out of the u32 range');
    }
    var rest = value;
    while (true) {
      var byte = rest & 0x7f;
      rest >>= 7;
      if (rest != 0) {
        byte |= 0x80;
      }
      _out.add(byte);
      if (rest == 0) {
        return;
      }
    }
  }

  void writeString(String value) {
    writeBytes(utf8.encode(value));
  }

  void writeBytes(List<int> value) {
    _checkBytes(value);
    // Proof of dead arm: a 4 GiB Dart list cannot exist here, so
    // this never fires; the source keeps the guard, so the lane does.
    if (value.length > 0xffffffff) {
      throw const PayloadTooLarge();
    }
    writeUleb128(value.length);
    _out.addAll(value);
  }

  void writeCapabilityDescriptor(CapabilityDescriptor value) {
    writeU16(value.id);
    writeU8(value.version);
    writeU16(value.flags);
    writeString(value.name);
  }

  void writeValue(Value value) {
    final v = value;
    if (v is ValueUnit) {
      writeU8(0x00);
    } else if (v is ValueBool) {
      writeU8(0x01);
      writeBool(v.value);
    } else if (v is ValueU8) {
      writeU8(0x02);
      writeU8(v.value);
    } else if (v is ValueU16) {
      writeU8(0x03);
      writeU16(v.value);
    } else if (v is ValueU32) {
      writeU8(0x04);
      writeU32(v.value);
    } else if (v is ValueI16) {
      writeU8(0x05);
      writeI16(v.value);
    } else if (v is ValueHandle) {
      writeU8(0x06);
      writeU16(v.value);
    } else if (v is ValueBytes) {
      writeU8(0x07);
      writeBytes(v.value);
    } else if (v is ValueString) {
      writeU8(0x08);
      writeString(v.value);
    }
  }

  void writeSlice(List<int> value) {
    _checkBytes(value);
    _out.addAll(value);
  }
}

void _checkU8(int value) {
  if (value < 0 || value > 0xff) {
    throw RangeError('u8 value $value out of range');
  }
}

void _checkU16(int value) {
  if (value < 0 || value > 0xffff) {
    throw RangeError('u16 value $value out of range');
  }
}

void _checkU32(int value) {
  if (value < 0 || value > 0xffffffff) {
    throw RangeError('u32 value $value out of range');
  }
}

void _checkBytes(List<int> bytes) {
  for (final byte in bytes) {
    if (byte < 0 || byte > 255) {
      throw RangeError('byte $byte out of the 0-255 range');
    }
  }
}

/// The public scalar decoder: the reading half of [BoardEncoder].
final class BoardDecoder {
  BoardDecoder(List<int> input)
      : _input = input,
        offset = 0 {
    _checkBytes(input);
  }

  final List<int> _input;
  int offset;

  int remainingLen() => _input.length - offset;

  void finish() {
    if (offset != _input.length) {
      throw const TrailingBytes();
    }
  }

  int readU8() {
    if (offset >= _input.length) {
      throw const InputTooShort();
    }
    return _input[offset++];
  }

  bool readBool() {
    final value = readU8();
    if (value == 0) {
      return false;
    }
    if (value == 1) {
      return true;
    }
    throw InvalidBool(value);
  }

  int readU16() {
    if (offset + 2 > _input.length) {
      throw const InputTooShort();
    }
    final value = _input[offset] | (_input[offset + 1] << 8);
    offset += 2;
    return value;
  }

  int readU32() {
    if (offset + 4 > _input.length) {
      throw const InputTooShort();
    }
    final value = _input[offset] |
        (_input[offset + 1] << 8) |
        (_input[offset + 2] << 16) |
        (_input[offset + 3] << 24);
    offset += 4;
    return value;
  }

  int readI16() {
    final raw = readU16();
    return raw >= 0x8000 ? raw - 0x10000 : raw;
  }

  int readUleb128() {
    var value = 0;
    var shift = 0;
    while (true) {
      if (shift >= 35) {
        throw const UlebOverflow();
      }
      int byte;
      try {
        byte = readU8();
      } on InputTooShort {
        throw const TruncatedUleb();
      }
      final chunk = byte & 0x7f;
      if (shift == 28 && chunk > 0x0f) {
        throw const UlebOverflow();
      }
      value |= chunk << shift;
      if (byte & 0x80 == 0) {
        return value;
      }
      shift += 7;
    }
  }

  String readString() {
    final bytes = readBytes();
    try {
      return utf8.decode(bytes);
    } on FormatException {
      throw const InvalidUtf8();
    }
  }

  List<int> readBytes() {
    final len = readUleb128();
    return readSlice(len);
  }

  List<int> readSlice(int len) {
    // NOTE: the source's checked_add overflow arm is unobservable
    // (unbounded Dart ints never wrap); the length check below
    // carries the same behavior.
    if (offset + len > _input.length) {
      throw const InputTooShort();
    }
    final slice = _input.sublist(offset, offset + len);
    offset += len;
    return slice;
  }

  CapabilityDescriptor readCapabilityDescriptor() => CapabilityDescriptor(
        id: readU16(),
        version: readU8(),
        flags: readU16(),
        name: readString(),
      );

  Value readValue() {
    final tag = readU8();
    if (tag == 0x00) {
      return const ValueUnit();
    }
    if (tag == 0x01) {
      return ValueBool(readBool());
    }
    if (tag == 0x02) {
      return ValueU8(readU8());
    }
    if (tag == 0x03) {
      return ValueU16(readU16());
    }
    if (tag == 0x04) {
      return ValueU32(readU32());
    }
    if (tag == 0x05) {
      return ValueI16(readI16());
    }
    if (tag == 0x06) {
      return ValueHandle(readU16());
    }
    if (tag == 0x07) {
      return ValueBytes(readBytes());
    }
    if (tag == 0x08) {
      return ValueString(readString());
    }
    throw UnsupportedValue(tag);
  }
}

void _validateFlags(int flags) {
  if (flags & ~allowedV1Flags != 0) {
    throw ReservedFlags(flags & ~allowedV1Flags);
  }
}

void _validateBootPolicy(int value) {
  if (value != bootStoreOnly &&
      value != bootRunAtBoot &&
      value != bootRunIfNoHost) {
    throw UnsupportedValue(value);
  }
}

/// Encodes a frame: version, flags, type, request id, ULEB length,
/// payload, then the CRC-16 over all of it.
List<int> encodeFrame(Frame frame) {
  _validateFlags(frame.flags);
  // Proof of dead arm: a 4 GiB payload cannot exist here; the source
  // keeps the guard, so the lane mirrors it.
  if (frame.payload.length > 0xffffffff) {
    throw const PayloadTooLarge();
  }
  final encoder = BoardEncoder()
    ..writeU8(protocolVersion)
    ..writeU8(frame.flags)
    ..writeU8(frame.messageType.value)
    ..writeU16(frame.requestId)
    ..writeUleb128(frame.payload.length)
    ..writeSlice(frame.payload);
  final raw = encoder.asSlice();
  final crc = crc16CcittFalse(raw);
  encoder
    ..writeU8(crc & 0xff)
    ..writeU8((crc >> 8) & 0xff);
  return encoder.asSlice();
}

/// Decodes a raw frame: length gate, CRC first, then header fields.
Frame decodeFrame(List<int> bytes) {
  _checkBytes(bytes);
  if (bytes.length < 8) {
    throw const InputTooShort();
  }
  final crcOffset = bytes.length - frameCrcBytes;
  final expected = bytes[crcOffset] | (bytes[crcOffset + 1] << 8);
  final actual = crc16CcittFalse(bytes.sublist(0, crcOffset));
  if (expected != actual) {
    throw const BadCrc();
  }
  final decoder = BoardDecoder(bytes.sublist(0, crcOffset));
  final version = decoder.readU8();
  if (version != protocolVersion) {
    throw UnsupportedVersion(version);
  }
  final flags = decoder.readU8();
  _validateFlags(flags);
  final messageType = MessageType(decoder.readU8());
  final requestId = decoder.readU16();
  final payloadLen = decoder.readUleb128();
  if (decoder.remainingLen() != payloadLen) {
    throw const PayloadLengthMismatch();
  }
  final payload = decoder.readSlice(payloadLen);
  return Frame(
    flags: flags,
    messageType: messageType,
    requestId: requestId,
    payload: payload,
  );
}

/// COBS-encodes [rawWithCrc] and appends the zero terminator.
List<int> encodeWireFrame(List<int> rawWithCrc) =>
    [...cobsEncode(rawWithCrc), 0];

/// Strips the zero terminator and COBS-decodes.
List<int> decodeWireFrame(List<int> wireFrame) {
  _checkBytes(wireFrame);
  if (wireFrame.isEmpty) {
    throw const InputTooShort();
  }
  if (wireFrame.last != 0) {
    throw const MissingTerminator();
  }
  return cobsDecode(wireFrame.sublist(0, wireFrame.length - 1));
}

/// Frame encode composed with wire encode.
List<int> encodeStreamFrame(Frame frame) => encodeWireFrame(encodeFrame(frame));

/// Wire decode composed with frame decode.
Frame decodeStreamFrame(List<int> wireFrame) =>
    decodeFrame(decodeWireFrame(wireFrame));

/// Consistent Overhead Byte Stuffing: removes all zero bytes.
List<int> cobsEncode(List<int> input) {
  _checkBytes(input);
  final out = <int>[0];
  var readIndex = 0;
  var codeIndex = 0;
  var code = 1;
  while (readIndex < input.length) {
    if (input[readIndex] == 0) {
      out[codeIndex] = code;
      codeIndex = out.length;
      out.add(0);
      code = 1;
      readIndex += 1;
    } else {
      out.add(input[readIndex]);
      code += 1;
      readIndex += 1;
      if (code == 0xff) {
        out[codeIndex] = code;
        if (readIndex == input.length) {
          return out;
        }
        codeIndex = out.length;
        out.add(0);
        code = 1;
      }
    }
  }
  out[codeIndex] = code;
  return out;
}

/// COBS decode: restores the stuffed zeroes.
List<int> cobsDecode(List<int> input) {
  _checkBytes(input);
  final out = <int>[];
  var readIndex = 0;
  while (readIndex < input.length) {
    final code = input[readIndex];
    if (code == 0) {
      throw const InvalidCobs();
    }
    readIndex += 1;
    // NOTE: the source's checked_add overflow arm maps to the same
    // InvalidCobs the length check below raises; unbounded Dart ints
    // need only the length check.
    final end = readIndex + code - 1;
    if (end > input.length) {
      throw const InvalidCobs();
    }
    for (var i = readIndex; i < end; i++) {
      if (input[i] == 0) {
        throw const InvalidCobs();
      }
    }
    out.addAll(input.sublist(readIndex, end));
    readIndex = end;
    if (code != 0xff && readIndex < input.length) {
      out.add(0);
    }
  }
  return out;
}

/// CRC-16/CCITT-FALSE: seed 0xffff, poly 0x1021, MSB first.
int crc16CcittFalse(List<int> bytes) {
  _checkBytes(bytes);
  var crc = 0xffff;
  for (final byte in bytes) {
    crc ^= byte << 8;
    for (var i = 0; i < 8; i++) {
      if (crc & 0x8000 != 0) {
        crc = ((crc << 1) ^ 0x1021) & 0xffff;
      } else {
        crc = (crc << 1) & 0xffff;
      }
    }
  }
  return crc;
}

/// Encodes a hello handshake.
List<int> encodeHello(Hello value) {
  final encoder = BoardEncoder()
    ..writeU8(value.minVersion)
    ..writeU8(value.maxVersion)
    ..writeString(value.hostName)
    ..writeU32(value.hostNonce);
  return encoder.asSlice();
}

/// Decodes a hello handshake.
Hello decodeHello(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = Hello(
    minVersion: decoder.readU8(),
    maxVersion: decoder.readU8(),
    hostName: decoder.readString(),
    hostNonce: decoder.readU32(),
  );
  decoder.finish();
  return value;
}

/// Encodes a hello acknowledgement.
List<int> encodeHelloAck(HelloAck value) {
  final encoder = BoardEncoder()
    ..writeU8(value.selectedVersion)
    ..writeString(value.boardName)
    ..writeString(value.runtimeName)
    ..writeU32(value.hostNonce)
    ..writeU32(value.boardNonce)
    ..writeU16(value.maxFramePayload);
  return encoder.asSlice();
}

/// Decodes a hello acknowledgement.
HelloAck decodeHelloAck(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = HelloAck(
    selectedVersion: decoder.readU8(),
    boardName: decoder.readString(),
    runtimeName: decoder.readString(),
    hostNonce: decoder.readU32(),
    boardNonce: decoder.readU32(),
    maxFramePayload: decoder.readU16(),
  );
  decoder.finish();
  return value;
}

/// Encodes one capability descriptor.
List<int> encodeCapabilityDescriptor(CapabilityDescriptor value) {
  final encoder = BoardEncoder()..writeCapabilityDescriptor(value);
  return encoder.asSlice();
}

/// Decodes one capability descriptor.
CapabilityDescriptor decodeCapabilityDescriptor(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = decoder.readCapabilityDescriptor();
  decoder.finish();
  return value;
}

/// Encodes a capability report; the header count must match.
List<int> encodeCapsReport(
    CapsReportHeader header, List<CapabilityDescriptor> capabilities) {
  if (header.capabilityCount != capabilities.length) {
    throw const PayloadLengthMismatch();
  }
  _checkU32(header.capabilityCount);
  final encoder = BoardEncoder()
    ..writeString(header.boardId)
    ..writeString(header.runtimeId)
    ..writeU32(header.maxProgramBytes)
    ..writeU8(header.maxStackValues)
    ..writeU8(header.maxHandles)
    ..writeBool(header.supportsStoreProgram)
    ..writeUleb128(header.capabilityCount);
  for (final capability in capabilities) {
    encoder.writeCapabilityDescriptor(capability);
  }
  return encoder.asSlice();
}

/// A decoded caps-report header plus the positioned decoder.
final class CapsReportHeaderDecode {
  const CapsReportHeaderDecode(this.header, this.decoder);

  final CapsReportHeader header;
  final BoardDecoder decoder;
}

/// Decodes a caps-report header, leaving the decoder at the first
/// capability entry.
CapsReportHeaderDecode decodeCapsReportHeader(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final header = CapsReportHeader(
    boardId: decoder.readString(),
    runtimeId: decoder.readString(),
    maxProgramBytes: decoder.readU32(),
    maxStackValues: decoder.readU8(),
    maxHandles: decoder.readU8(),
    supportsStoreProgram: decoder.readBool(),
    capabilityCount: decoder.readUleb128(),
  );
  return CapsReportHeaderDecode(header, decoder);
}

/// Encodes a program-begin opener.
List<int> encodeProgramBegin(ProgramBegin value) {
  final encoder = BoardEncoder()
    ..writeU16(value.programId)
    ..writeU8(value.format.asU8)
    ..writeU32(value.totalLen)
    ..writeU32(value.programCrc32);
  return encoder.asSlice();
}

/// Decodes a program-begin opener.
ProgramBegin decodeProgramBegin(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = ProgramBegin(
    programId: decoder.readU16(),
    format: ProgramFormat.fromU8(decoder.readU8()),
    totalLen: decoder.readU32(),
    programCrc32: decoder.readU32(),
  );
  decoder.finish();
  return value;
}

/// Encodes one program chunk.
List<int> encodeProgramChunk(ProgramChunk value) {
  final encoder = BoardEncoder()
    ..writeU16(value.programId)
    ..writeU32(value.offset)
    ..writeBytes(value.bytes);
  return encoder.asSlice();
}

/// Decodes one program chunk.
ProgramChunk decodeProgramChunk(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = ProgramChunk(
    programId: decoder.readU16(),
    offset: decoder.readU32(),
    bytes: decoder.readBytes(),
  );
  decoder.finish();
  return value;
}

/// Encodes a program-end closer.
List<int> encodeProgramEnd(ProgramEnd value) {
  final encoder = BoardEncoder()..writeU16(value.programId);
  return encoder.asSlice();
}

/// Decodes a program-end closer.
ProgramEnd decodeProgramEnd(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = ProgramEnd(programId: decoder.readU16());
  decoder.finish();
  return value;
}

/// Encodes a run request; reserved flag bits are rejected.
List<int> encodeRunRequest(RunRequest value) {
  if (value.flags & ~allowedRunFlags != 0) {
    throw ReservedFlags(value.flags & ~allowedRunFlags);
  }
  final encoder = BoardEncoder()
    ..writeU16(value.programId)
    ..writeU8(value.flags)
    ..writeU32(value.instructionBudget)
    ..writeU32(value.timeBudgetMs);
  return encoder.asSlice();
}

/// Decodes a run request.
RunRequest decodeRunRequest(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final programId = decoder.readU16();
  final flags = decoder.readU8();
  if (flags & ~allowedRunFlags != 0) {
    throw ReservedFlags(flags & ~allowedRunFlags);
  }
  final value = RunRequest(
    programId: programId,
    flags: flags,
    instructionBudget: decoder.readU32(),
    timeBudgetMs: decoder.readU32(),
  );
  decoder.finish();
  return value;
}

/// Encodes a run-report header.
List<int> encodeRunReportHeader(RunReportHeader value) {
  final encoder = BoardEncoder()
    ..writeU16(value.programId)
    ..writeU8(value.status.asU8)
    ..writeU32(value.instructionsExecuted)
    ..writeU32(value.elapsedMs)
    ..writeU8(value.stackDepth)
    ..writeU8(value.openHandles)
    ..writeUleb128(value.returnCount);
  return encoder.asSlice();
}

/// A decoded run-report header plus the positioned decoder.
final class RunReportHeaderDecode {
  const RunReportHeaderDecode(this.header, this.decoder);

  final RunReportHeader header;
  final BoardDecoder decoder;
}

/// Decodes a run-report header, leaving the decoder at the returns.
RunReportHeaderDecode decodeRunReportHeader(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = RunReportHeader(
    programId: decoder.readU16(),
    status: RunStatus.fromU8(decoder.readU8()),
    instructionsExecuted: decoder.readU32(),
    elapsedMs: decoder.readU32(),
    stackDepth: decoder.readU8(),
    openHandles: decoder.readU8(),
    returnCount: decoder.readUleb128(),
  );
  return RunReportHeaderDecode(value, decoder);
}

/// Encodes a store-program request; the boot policy is validated.
List<int> encodeStoreProgram(StoreProgram value) {
  _validateBootPolicy(value.bootPolicy);
  final encoder = BoardEncoder()
    ..writeU16(value.programId)
    ..writeU8(value.slot)
    ..writeU8(value.bootPolicy);
  return encoder.asSlice();
}

/// Decodes a store-program request.
StoreProgram decodeStoreProgram(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = StoreProgram(
    programId: decoder.readU16(),
    slot: decoder.readU8(),
    bootPolicy: decoder.readU8(),
  );
  _validateBootPolicy(value.bootPolicy);
  decoder.finish();
  return value;
}

/// Encodes an error payload.
List<int> encodeErrorPayload(ErrorPayload value) {
  final encoder = BoardEncoder()
    ..writeU16(value.code)
    ..writeU16(value.requestId)
    ..writeU16(value.programId)
    ..writeU32(value.bytecodeOffset)
    ..writeString(value.message);
  return encoder.asSlice();
}

/// Decodes an error payload.
ErrorPayload decodeErrorPayload(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = ErrorPayload(
    code: decoder.readU16(),
    requestId: decoder.readU16(),
    programId: decoder.readU16(),
    bytecodeOffset: decoder.readU32(),
    message: decoder.readString(),
  );
  decoder.finish();
  return value;
}

/// Encodes a ping nonce.
List<int> encodePing(Ping value) {
  final encoder = BoardEncoder()..writeU32(value.nonce);
  return encoder.asSlice();
}

/// Decodes a ping nonce.
Ping decodePing(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = Ping(nonce: decoder.readU32());
  decoder.finish();
  return value;
}

/// Encodes a pong nonce.
List<int> encodePong(Pong value) {
  final encoder = BoardEncoder()..writeU32(value.nonce);
  return encoder.asSlice();
}

/// Decodes a pong nonce.
Pong decodePong(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = Pong(nonce: decoder.readU32());
  decoder.finish();
  return value;
}

/// Encodes one typed value.
List<int> encodeValue(Value value) {
  final encoder = BoardEncoder()..writeValue(value);
  return encoder.asSlice();
}

/// Decodes one typed value.
Value decodeValue(List<int> bytes) {
  final decoder = BoardDecoder(bytes);
  final value = decoder.readValue();
  decoder.finish();
  return value;
}
