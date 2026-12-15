/// Reference mirrors and edge census for `coding_adventures_boardvm`.
///
/// The `ref/` group transcribes the 15 Rust `#[test]`s one by one
/// (same vectors, same loops, same assertions, strengthened to exact
/// error equality where the source uses `matches!`). The remaining
/// groups pin uleb edges, COBS edges, frame gates, payload gates,
/// all 15 error messages byte-for-byte, and the value semantics of
/// every type.
library;

import 'dart:io';

import 'package:coding_adventures_boardvm/boardvm.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart'
    hide encodeValue;

/// Throws unless [fn] raises the [ProtocolError] equal to [want].
void expectError(void Function() fn, ProtocolError want) {
  try {
    fn();
  } on ProtocolError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.debugName == want.debugName).toBeTruthy();
    expect(e.toString() == want.toString()).toBeTruthy();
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
    ..add('ref/crc16-matches-standard-check-vector', (_) {
      expect(crc16CcittFalse(
                  [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39]) ==
              0x29B1)
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/encodes-uleb128-boundaries', (_) {
      final encoder = BoardEncoder();
      for (final value in [0, 127, 128, 16383, 16384]) {
        encoder.writeUleb128(value);
      }
      expect(encoder.asSlice()).toEqual([
        0x00,
        0x7F,
        0x80,
        0x01,
        0xFF,
        0x7F,
        0x80,
        0x80,
        0x01,
      ]);
      return const Pass();
    })
    ..add('ref/encodes-and-decodes-hello-payload', (_) {
      final hello = Hello(
          minVersion: 1, maxVersion: 1, hostName: 'bvm', hostNonce: 0x1234ABCD);
      final payload = encodeHello(hello);
      expect(payload).toEqual(goldenHelloPayloadBvmV1);
      expect(decodeHello(payload) == hello).toBeTruthy();
      return const Pass();
    })
    ..add('ref/encodes-raw-frame-with-crc', (_) {
      final payload = [
        0x01,
        0x01,
        0x03,
        0x62,
        0x76,
        0x6d,
        0xCD,
        0xAB,
        0x34,
        0x12
      ];
      final frame = Frame(
          flags: flagResponseRequired,
          messageType: MessageType.hello,
          requestId: 0x1234,
          payload: payload);
      final raw = encodeFrame(frame);
      expect(raw).toEqual(goldenHelloRawFrameBvmV1);
      expect(decodeFrame(raw) == frame).toBeTruthy();
      return const Pass();
    })
    ..add('ref/encodes-hello-wire-frame-golden-vector', (_) {
      final frame = Frame(
          flags: flagResponseRequired,
          messageType: MessageType.hello,
          requestId: 0x1234,
          payload: goldenHelloPayloadBvmV1);
      final raw = encodeFrame(frame);
      final wire = encodeStreamFrame(frame);
      expect(raw.sublist(0, goldenHelloRawFrameBvmV1.length))
          .toEqual(goldenHelloRawFrameBvmV1);
      expect(wire).toEqual(goldenHelloWireFrameBvmV1);
      return const Pass();
    })
    ..add('ref/rejects-bad-crc', (_) {
      final raw = [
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
      raw[8] ^= 0x01;
      expectError(
        () => decodeFrame(raw),
        const BadCrc(),
      );
      return const Pass();
    })
    ..add('ref/cobs-round-trips-payload-with-zeroes', (_) {
      final raw = [0x11, 0x00, 0x22, 0x33, 0x00, 0x44];
      final encoded = encodeWireFrame(raw);
      expect(encoded).toEqual([0x02, 0x11, 0x03, 0x22, 0x33, 0x02, 0x44, 0x00]);
      expect(decodeWireFrame(encoded)).toEqual(raw);
      return const Pass();
    })
    ..add('ref/cobs-rejects-zero-data-with-valid-crc', (_) {
      final frame = Frame(
          flags: 0,
          messageType: const MessageType(0),
          requestId: 1,
          payload: []);
      final raw = encodeFrame(frame);
      // Fixture raw frame CRC must be valid.
      expect(decodeFrame(raw) == frame).toBeTruthy();
      // Code 3 copies version and flags as data (including this
      // illegal zero); its implicit separator reconstructs
      // message_type = 0.
      final malformed = <int>[3, raw[0], raw[1]];
      malformed.addAll(cobsEncode(raw.sublist(3)));
      final blockLen = malformed.length;
      expect(malformed.contains(0)).toBeTruthy();
      malformed.add(0);
      expectError(
        () => decodeWireFrame(malformed),
        const InvalidCobs(),
      );
      expect(blockLen + 1 == malformed.length).toBeTruthy();
      return const Pass();
    })
    ..add('ref/cobs-canonical-full-nonzero-blocks', (_) {
      for (final length in [254, 508]) {
        final raw = List.filled(length, 0x7A);
        final encoded = encodeWireFrame(raw);
        expect(encoded.length == length + length ~/ 254 + 1).toBeTruthy();
        for (var block = 0; block < length ~/ 254; block++) {
          expect(encoded[block * 255] == 0xFF).toBeTruthy();
        }
        expect(encoded[encoded.length - 1] == 0x00).toBeTruthy();
        final decoded = decodeWireFrame(encoded);
        expect(decoded.length == raw.length).toBeTruthy();
        expect(decoded).toEqual(raw);
      }
      return const Pass();
    })
    ..add('ref/encodes-and-decodes-stream-frame', (_) {
      final payload = [0x14, 0x00, 0x00, 0x00];
      final frame = Frame(
          flags: flagResponseRequired,
          messageType: MessageType.ping,
          requestId: 7,
          payload: payload);
      final wire = encodeStreamFrame(frame);
      expect(wire[wire.length - 1] == 0).toBeTruthy();
      expect(decodeStreamFrame(wire) == frame).toBeTruthy();
      return const Pass();
    })
    ..add('ref/reserves-bootloader-reboot-message', (_) {
      expect(MessageType.bootloaderReboot.value == 0x16).toBeTruthy();
      expect(MessageType.bootloaderReboot.isVendorExtension).toEqual(false);
      return const Pass();
    })
    ..add('ref/rejects-reserved-frame-flags', (_) {
      final frame = Frame(
          flags: flagCompressedPayload,
          messageType: MessageType.ping,
          requestId: 1,
          payload: []);
      expectError(
        () => encodeFrame(frame),
        const ReservedFlags(flagCompressedPayload),
      );
      return const Pass();
    })
    ..add('ref/encodes-upload-and-run-payloads', (_) {
      final begin = ProgramBegin(
          programId: 1,
          format: ProgramFormat.bvmModule,
          totalLen: 36,
          programCrc32: 0xCAFEBABE);
      final beginBytes = encodeProgramBegin(begin);
      expect(beginBytes).toEqual(goldenProgramBeginPayloadBvmV1);
      expect(decodeProgramBegin(beginBytes) == begin).toBeTruthy();
      final run = RunRequest(
          programId: 1,
          flags: runFlagResetVmBeforeRun | runFlagBackgroundRun,
          instructionBudget: 1000,
          timeBudgetMs: 0);
      final runBytes = encodeRunRequest(run);
      expect(runBytes).toEqual(goldenRunBackgroundPayloadBvmV1);
      expect(decodeRunRequest(runBytes) == run).toBeTruthy();
      return const Pass();
    })
    ..add('ref/caps-report-header-leaves-decoder', (_) {
      final caps = [
        CapabilityDescriptor(
            id: capProgramRamExec,
            version: 1,
            flags: capFlagProtocolFeature,
            name: 'program.ram_exec'),
        CapabilityDescriptor(
            id: capProgramStore,
            version: 1,
            flags: capFlagProtocolFeature,
            name: 'program.store'),
      ];
      final header = CapsReportHeader(
        boardId: 'uno-r4-minima',
        runtimeId: 'board-vm-rust',
        maxProgramBytes: 1024,
        maxStackValues: 8,
        maxHandles: 8,
        supportsStoreProgram: true,
        capabilityCount: caps.length,
      );
      final bytes = encodeCapsReport(header, caps);
      final decoded = decodeCapsReportHeader(bytes);
      expect(decoded.header == header).toBeTruthy();
      expect(decoded.decoder.readCapabilityDescriptor() == caps[0])
          .toBeTruthy();
      expect(decoded.decoder.readCapabilityDescriptor() == caps[1])
          .toBeTruthy();
      decoded.decoder.finish();
      return const Pass();
    })
    ..add('ref/values-reject-unknown-tag', (_) {
      expectError(
        () => decodeValue([0x99]),
        const UnsupportedValue(0x99),
      );
      return const Pass();
    })
    ..add('edge/uleb-decode-edges', (_) {
      // Max u32 and its 5-byte form.
      final encoder = BoardEncoder()..writeUleb128(0xffffffff);
      expect(encoder.asSlice()).toEqual([0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
      expect(BoardDecoder([0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).readUleb128() ==
              0xffffffff)
          .toBeTruthy();
      // Fifth byte with high bits set overflows u32.
      expectError(
        () => BoardDecoder([0xFF, 0xFF, 0xFF, 0xFF, 0x10]).readUleb128(),
        const UlebOverflow(),
      );
      // Six continuation bytes overflow before reading further.
      expectError(
        () => BoardDecoder([0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00])
            .readUleb128(),
        const UlebOverflow(),
      );
      // Truncated varints name the uleb, not the field.
      expectError(
        () => BoardDecoder([0x80]).readUleb128(),
        const TruncatedUleb(),
      );
      expectError(
        () => BoardDecoder([]).readUleb128(),
        const TruncatedUleb(),
      );
      expect(BoardDecoder([0xAC, 0x02]).readUleb128() == 300).toBeTruthy();
      expectRangeError(() => BoardEncoder().writeUleb128(-1));
      expectRangeError(() => BoardEncoder().writeUleb128(0x100000000));
      return const Pass();
    })
    ..add('edge/cobs-edges', (_) {
      expect(cobsEncode([])).toEqual([1]);
      expect(cobsDecode([1])).toEqual(<int>[]);
      expect(cobsEncode([0])).toEqual([1, 1]);
      expect(cobsDecode([1, 1])).toEqual([0]);
      // A zero code byte is never valid.
      expectError(
        () => cobsDecode([0]),
        const InvalidCobs(),
      );
      // A code overrunning the input ends the block early.
      expectError(
        () => cobsDecode([0x03, 0x11]),
        const InvalidCobs(),
      );
      // Zeros inside a copy range are illegal.
      expectError(
        () => cobsDecode([0x02, 0x00]),
        const InvalidCobs(),
      );
      // Final block appends no trailing zero.
      expect(cobsDecode([0x02, 0x11])).toEqual([0x11]);
      // Wire framing gates.
      expectError(
        () => decodeWireFrame([]),
        const InputTooShort(),
      );
      expectError(
        () => decodeWireFrame([0x01, 0x02]),
        const MissingTerminator(),
      );
      expectRangeError(() => cobsEncode([256]));
      expectRangeError(() => cobsDecode([-1]));
      expectRangeError(() => decodeWireFrame([1, 300, 0]));
      return const Pass();
    })
    ..add('edge/frame-gates', (_) {
      expectError(
        () => decodeFrame([1, 2, 3]),
        const InputTooShort(),
      );
      List<int> rawWithCrc(List<int> body) {
        final crc = crc16CcittFalse(body);
        return [...body, crc & 0xff, (crc >> 8) & 0xff];
      }

      // Version gate runs after CRC.
      expectError(
        () => decodeFrame(rawWithCrc([2, 1, 1, 0, 0, 0])),
        const UnsupportedVersion(2),
      );
      // Reserved decode flags name the offending bits.
      expectError(
        () => decodeFrame(rawWithCrc([1, 0x08, 1, 0, 0, 0])),
        const ReservedFlags(0x08),
      );
      // Declared length past the body mismatches.
      expectError(
        () => decodeFrame(rawWithCrc([1, 1, 1, 0, 0, 5, 1, 2, 3])),
        const PayloadLengthMismatch(),
      );
      // Message types are unvalidated: 0x00 and 0xFF pass.
      for (final type in [0, 0xFF]) {
        final frame = decodeFrame(rawWithCrc([1, 1, type, 7, 0, 0]));
        expect(frame.messageType == MessageType(type)).toBeTruthy();
        expect(frame.requestId == 7).toBeTruthy();
      }
      // Encode-side range checks.
      expectRangeError(() => encodeFrame(Frame(
          flags: 1,
          messageType: const MessageType(0x100),
          requestId: 1,
          payload: [])));
      expectRangeError(() => encodeFrame(Frame(
          flags: 1,
          messageType: MessageType.ping,
          requestId: 0x10000,
          payload: [])));
      // Out-of-u8 flags hit the domain gate first (bits outside
      // 0x07 always trip it), never RangeError.
      expectError(
        () => encodeFrame(Frame(
            flags: 0x1ff,
            messageType: MessageType.ping,
            requestId: 1,
            payload: [])),
        const ReservedFlags(0x1f8),
      );
      expectRangeError(() => decodeFrame([1, 2, 3, 4, 5, 6, 7, 256]));
      return const Pass();
    })
    ..add('edge/payload-gates', (_) {
      // Every payload round-trips, and trailing bytes fail.
      final helloAck = HelloAck(
          selectedVersion: 1,
          boardName: 'uno',
          runtimeName: 'rust',
          hostNonce: 1,
          boardNonce: 2,
          maxFramePayload: 512);
      expect(decodeHelloAck(encodeHelloAck(helloAck)) == helloAck).toBeTruthy();
      expectError(
        () => decodeHelloAck([...encodeHelloAck(helloAck), 0]),
        const TrailingBytes(),
      );
      final chunk = ProgramChunk(programId: 3, offset: 0x100, bytes: [9, 8, 7]);
      expect(decodeProgramChunk(encodeProgramChunk(chunk)) == chunk)
          .toBeTruthy();
      expect(decodeProgramChunk(encodeProgramChunk(
              ProgramChunk(programId: 3, offset: 0, bytes: []))).bytes.isEmpty)
          .toBeTruthy();
      expect(decodeProgramEnd(
                  encodeProgramEnd(const ProgramEnd(programId: 9))) ==
              const ProgramEnd(programId: 9))
          .toBeTruthy();
      // Boot policy validates both directions.
      expectError(
        () => encodeStoreProgram(
            StoreProgram(programId: 1, slot: 0, bootPolicy: 3)),
        const UnsupportedValue(3),
      );
      expectError(
        () => decodeStoreProgram([1, 0, 0, 3]),
        const UnsupportedValue(3),
      );
      for (final policy in [bootStoreOnly, bootRunAtBoot, bootRunIfNoHost]) {
        final store = StoreProgram(programId: 1, slot: 0, bootPolicy: policy);
        expect(decodeStoreProgram(encodeStoreProgram(store)) == store)
            .toBeTruthy();
      }
      // Run flags validate on decode too.
      expectError(
        () => decodeRunRequest([1, 0, 0x08, 0, 0, 0, 0, 0, 0, 0, 0]),
        const ReservedFlags(0x08),
      );
      // Run-report headers stream their returns.
      final header = RunReportHeader(
          programId: 4,
          status: RunStatus.halted,
          instructionsExecuted: 10,
          elapsedMs: 20,
          stackDepth: 1,
          openHandles: 0,
          returnCount: 2);
      final headerBytes = encodeRunReportHeader(header);
      final withReturns = [
        ...headerBytes,
        ...encodeValue(const ValueU8(7)),
        ...encodeValue(const ValueBool(true)),
      ];
      final decoded = decodeRunReportHeader(withReturns);
      expect(decoded.header == header).toBeTruthy();
      expect(decoded.decoder.readValue() == const ValueU8(7)).toBeTruthy();
      expect(decoded.decoder.readValue() == const ValueBool(true)).toBeTruthy();
      decoded.decoder.finish();
      // Every run status codes, and 0x05 does not.
      for (final status in RunStatus.values) {
        expect(RunStatus.fromU8(status.asU8) == status).toBeTruthy();
      }
      expectError(
        () => RunStatus.fromU8(0x05),
        const UnsupportedValue(0x05),
      );
      expectError(
        () => ProgramFormat.fromU8(0x02),
        const UnsupportedValue(0x02),
      );
      // Scalars: bools, strings, ints.
      expectError(
        () => BoardDecoder([0x02]).readBool(),
        const InvalidBool(0x02),
      );
      expectError(
        () => BoardDecoder([0x01, 0xff]).readString(),
        const InvalidUtf8(),
      );
      expectError(
        () => BoardDecoder([0x01]).readU16(),
        const InputTooShort(),
      );
      expectError(
        () => BoardDecoder([0x01, 0x02, 0x03]).readU32(),
        const InputTooShort(),
      );
      expect(BoardDecoder([0xFF, 0xFF]).readI16() == -1).toBeTruthy();
      expect(BoardDecoder([0x00, 0x80]).readI16() == -32768).toBeTruthy();
      expectRangeError(() => BoardEncoder().writeI16(32768));
      expectRangeError(() => BoardEncoder().writeI16(-32769));
      expectRangeError(() => BoardEncoder().writeU8(256));
      expectRangeError(() => BoardEncoder().writeU16(-1));
      expectRangeError(() => BoardEncoder().writeU32(0x100000000));
      return const Pass();
    })
    ..add('edge/value-codecs', (_) {
      // Every tag round-trips through the value codec.
      final cases = <Value>[
        const ValueUnit(),
        const ValueBool(false),
        const ValueU8(255),
        const ValueU16(0xFFFF),
        const ValueU32(0xFFFFFFFF),
        const ValueI16(-1),
        const ValueHandle(0),
        ValueBytes([0, 1, 2]),
        const ValueString(''),
      ];
      for (final value in cases) {
        expect(decodeValue(encodeValue(value)) == value).toBeTruthy();
      }
      // i16 extremes encode little-endian.
      final encoder = BoardEncoder()..writeI16(-32768);
      expect(encoder.asSlice()).toEqual([0x00, 0x80]);
      // First unassigned tag after 0x08.
      expectError(
        () => decodeValue([0x09]),
        const UnsupportedValue(0x09),
      );
      // Truncated tagged bodies name the field, not the tag.
      expectError(
        () => decodeValue([0x03, 0x01]),
        const InputTooShort(),
      );
      expectRangeError(() => encodeValue(const ValueU8(256)));
      expectRangeError(() => encodeValue(ValueBytes([1, -1])));
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      // Rust has no Display impl: these are derived Debug strings.
      final cases = <ProtocolError, String>{
        const OutputTooSmall(): 'OutputTooSmall',
        const InputTooShort(): 'InputTooShort',
        const MissingTerminator(): 'MissingTerminator',
        const InvalidCobs(): 'InvalidCobs',
        const TruncatedUleb(): 'TruncatedUleb',
        const UlebOverflow(): 'UlebOverflow',
        const PayloadTooLarge(): 'PayloadTooLarge',
        const PayloadLengthMismatch(): 'PayloadLengthMismatch',
        const BadCrc(): 'BadCrc',
        const UnsupportedVersion(2): 'UnsupportedVersion(2)',
        const ReservedFlags(8): 'ReservedFlags(8)',
        const UnsupportedValue(153): 'UnsupportedValue(153)',
        const InvalidBool(2): 'InvalidBool(2)',
        const InvalidUtf8(): 'InvalidUtf8',
        const TrailingBytes(): 'TrailingBytes',
      };
      expect(cases.length == 15).toBeTruthy();
      cases.forEach((error, text) {
        expect(error.toString()).toEqual(text);
        expect(error.debugName).toEqual(text.split('(').first);
      });
      return const Pass();
    })
    ..add('edge/type-semantics', (_) {
      // All 22 message-type constants, verified against the source.
      final types = <MessageType, int>{
        MessageType.hello: 0x01,
        MessageType.helloAck: 0x02,
        MessageType.capsQuery: 0x03,
        MessageType.capsReport: 0x04,
        MessageType.programBegin: 0x05,
        MessageType.programChunk: 0x06,
        MessageType.programEnd: 0x07,
        MessageType.run: 0x08,
        MessageType.runReport: 0x09,
        MessageType.stop: 0x0A,
        MessageType.resetVm: 0x0B,
        MessageType.storeProgram: 0x0C,
        MessageType.runStored: 0x0D,
        MessageType.readState: 0x0E,
        MessageType.stateReport: 0x0F,
        MessageType.subscribe: 0x10,
        MessageType.event: 0x11,
        MessageType.log: 0x12,
        MessageType.error: 0x13,
        MessageType.ping: 0x14,
        MessageType.pong: 0x15,
        MessageType.bootloaderReboot: 0x16,
      };
      expect(types.length == 22).toBeTruthy();
      types.forEach((type, value) {
        expect(type.value == value).toBeTruthy();
        expect(type.isVendorExtension).toEqual(false);
        expect(type == MessageType(value)).toBeTruthy();
      });
      // The vendor boundary is 0x80, inclusive above.
      expect(const MessageType(0x7F).isVendorExtension).toEqual(false);
      expect(const MessageType(0x80).isVendorExtension).toBeTruthy();
      expect(const MessageType(0xFF).isVendorExtension).toBeTruthy();
      // Protocol constants.
      expect(protocolVersion == 1).toBeTruthy();
      expect(frameCrcBytes == 2).toBeTruthy();
      expect(flagResponseRequired == 1).toBeTruthy();
      expect(flagIsResponse == 2).toBeTruthy();
      expect(flagIsErrorResponse == 4).toBeTruthy();
      expect(flagCompressedPayload == 8).toBeTruthy();
      expect(allowedV1Flags == 0x07).toBeTruthy();
      expect(capProgramRamExec == 0x7001).toBeTruthy();
      expect(capProgramStore == 0x7002).toBeTruthy();
      expect(capTransportPipelining == 0x7003).toBeTruthy();
      expect(capFlagBytecodeCallable == 0x01).toBeTruthy();
      expect(capFlagProtocolFeature == 0x02).toBeTruthy();
      expect(capFlagBoardMetadata == 0x04).toBeTruthy();
      expect(runFlagResetVmBeforeRun == 1).toBeTruthy();
      expect(runFlagKeepHandlesAfterRun == 2).toBeTruthy();
      expect(runFlagBackgroundRun == 4).toBeTruthy();
      expect(allowedRunFlags == 0x07).toBeTruthy();
      expect(bootStoreOnly == 0).toBeTruthy();
      expect(bootRunAtBoot == 1).toBeTruthy();
      expect(bootRunIfNoHost == 2).toBeTruthy();
      expect(noProgramId == 0xFFFF).toBeTruthy();
      expect(noBytecodeOffset == 0xFFFFFFFF).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      // Every type: equality, inequality, hash agreement, strings.
      void check<T>(T a, T b, T c) {
        expect(a == b).toBeTruthy();
        expect(a.hashCode == b.hashCode).toBeTruthy();
        expect(a == c).toEqual(false);
        expect(a == Object()).toEqual(false);
        expect(a.toString().isNotEmpty).toBeTruthy();
      }

      final errors = <ProtocolError>[
        const OutputTooSmall(),
        const InputTooShort(),
        const MissingTerminator(),
        const InvalidCobs(),
        const TruncatedUleb(),
        const UlebOverflow(),
        const PayloadTooLarge(),
        const PayloadLengthMismatch(),
        const BadCrc(),
        const UnsupportedVersion(2),
        const ReservedFlags(8),
        const UnsupportedValue(153),
        const InvalidBool(2),
        const InvalidUtf8(),
        const TrailingBytes(),
      ];
      expect(errors.length == 15).toBeTruthy();
      for (var i = 0; i < errors.length; i++) {
        final next = errors[(i + 1) % errors.length];
        check(errors[i], errors[i], next);
      }
      // Tuple payloads discriminate.
      expect(const UnsupportedVersion(2) == const UnsupportedVersion(3))
          .toEqual(false);
      expect(const ReservedFlags(8) == const ReservedFlags(9)).toEqual(false);
      expect(const UnsupportedValue(1) == const UnsupportedValue(2))
          .toEqual(false);
      expect(const InvalidBool(2) == const InvalidBool(3)).toEqual(false);

      check(const MessageType(20), const MessageType(20), MessageType.pong);
      expect(const MessageType(20).toString()).toEqual('MessageType(20)');

      final values = <Value>[
        const ValueUnit(),
        const ValueBool(true),
        const ValueU8(7),
        const ValueU16(7),
        const ValueU32(7),
        const ValueI16(-7),
        const ValueHandle(7),
        ValueBytes([7]),
        const ValueString('seven'),
      ];
      for (var i = 0; i < values.length; i++) {
        check(values[i], values[i], values[(i + 1) % values.length]);
      }
      expect(const ValueUnit().toString()).toEqual('Value.unit');
      expect(ValueBytes([1, 2]).toString()).toEqual('Value.bytes(2 bytes)');

      Frame frame(int req) => Frame(
          flags: 1,
          messageType: MessageType.ping,
          requestId: req,
          payload: [9]);
      check(frame(1), frame(1), frame(2));
      expect(frame(3).toString().contains('req: 3')).toBeTruthy();

      Hello hello(String name) =>
          Hello(minVersion: 1, maxVersion: 1, hostName: name, hostNonce: 5);
      check(hello('a'), hello('a'), hello('b'));

      HelloAck ack(String board) => HelloAck(
          selectedVersion: 1,
          boardName: board,
          runtimeName: 'r',
          hostNonce: 1,
          boardNonce: 2,
          maxFramePayload: 64);
      check(ack('a'), ack('a'), ack('b'));

      CapabilityDescriptor cap(int id) =>
          CapabilityDescriptor(id: id, version: 1, flags: 2, name: 'n');
      check(cap(1), cap(1), cap(2));

      CapsReportHeader caps(String board) => CapsReportHeader(
          boardId: board,
          runtimeId: 'r',
          maxProgramBytes: 1,
          maxStackValues: 2,
          maxHandles: 3,
          supportsStoreProgram: true,
          capabilityCount: 0);
      check(caps('a'), caps('a'), caps('b'));

      const beginA = ProgramBegin(
          programId: 1,
          format: ProgramFormat.bvmModule,
          totalLen: 2,
          programCrc32: 3);
      const beginB = ProgramBegin(
          programId: 9,
          format: ProgramFormat.bvmModule,
          totalLen: 2,
          programCrc32: 3);
      check(beginA, beginA, beginB);

      ProgramChunk chunk(int off) =>
          ProgramChunk(programId: 1, offset: off, bytes: [1]);
      check(chunk(1), chunk(1), chunk(2));
      expect(chunk(5).toString()).toEqual('ProgramChunk(1 @ 5, 1 bytes)');

      check(const ProgramEnd(programId: 1), const ProgramEnd(programId: 1),
          const ProgramEnd(programId: 2));

      RunRequest run(int flags) => RunRequest(
          programId: 1, flags: flags, instructionBudget: 2, timeBudgetMs: 3);
      check(run(1), run(1), run(2));

      RunReportHeader report(RunStatus status) => RunReportHeader(
          programId: 1,
          status: status,
          instructionsExecuted: 2,
          elapsedMs: 3,
          stackDepth: 4,
          openHandles: 5,
          returnCount: 0);
      check(report(RunStatus.halted), report(RunStatus.halted),
          report(RunStatus.running));

      StoreProgram store(int slot) =>
          StoreProgram(programId: 1, slot: slot, bootPolicy: 0);
      check(store(1), store(1), store(2));

      ErrorPayload err(int code) => ErrorPayload(
          code: code,
          requestId: 1,
          programId: 2,
          bytecodeOffset: 3,
          message: 'm');
      check(err(1), err(1), err(2));

      check(const Ping(nonce: 1), const Ping(nonce: 1), const Ping(nonce: 2));
      check(const Pong(nonce: 1), const Pong(nonce: 1), const Pong(nonce: 2));

      // Encoder length observers.
      final encoder = BoardEncoder();
      expect(encoder.isEmpty).toBeTruthy();
      expect(encoder.length == 0).toBeTruthy();
      encoder.writeU8(1);
      expect(encoder.isEmpty).toEqual(false);
      expect(encoder.length == 1).toBeTruthy();

      // Encode-side run-flag gate (decode side is pinned above).
      expectError(
        () => encodeRunRequest(RunRequest(
            programId: 1, flags: 0x08, instructionBudget: 0, timeBudgetMs: 0)),
        const ReservedFlags(0x08),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
