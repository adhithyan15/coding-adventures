/// Seeded properties for `coding_adventures_boardvm`, on the
/// in-lane `pbt` engine: uleb/codec length models, COBS shape,
/// CRC determinism, frame and stream round-trips, value and
/// payload round-trips, and flag passthrough — all fixed-seed.
library;

import 'dart:io';

import 'package:coding_adventures_boardvm/boardvm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart'
    hide encodeValue;

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

int ulebLen(int value) {
  if (value < 128) return 1;
  if (value < 16384) return 2;
  if (value < 2097152) return 3;
  if (value < 268435456) return 4;
  return 5;
}

/// Printable-ASCII strings plus fixed multibyte samples.
Gen<String> genName() => Gen.oneOf([
      Gen.list(0, 24, Gen.u8()).map((bytes) =>
          String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
      Gen.constant(''),
      Gen.constant('uno-r4-minima'),
      Gen.constant('héllo→world✓'),
    ]);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/uleb-round-trip', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        (big) {
          final value = big.toInt();
          final encoder = BoardEncoder()..writeUleb128(value);
          final bytes = encoder.asSlice();
          if (bytes.length != ulebLen(value)) return false;
          return BoardDecoder(bytes).readUleb128() == value;
        },
        PbtOptions(numTests: 400, seed: BigInt.from(21901)),
      );
      return const Pass();
    })
    ..add('props/cobs-shape', (_) {
      assertProperty(
        Gen.bytes(0, 300),
        (input) {
          final encoded = cobsEncode(input);
          if (encoded.contains(0)) return false;
          if (encoded.length > input.length + input.length ~/ 254 + 1) {
            return false;
          }
          return listsEqual(cobsDecode(encoded), input);
        },
        PbtOptions(numTests: 400, seed: BigInt.from(21902)),
      );
      return const Pass();
    })
    ..add('props/crc-model', (_) {
      assertProperty(
        Gen.bytes(0, 64),
        (input) {
          final once = crc16CcittFalse(input);
          if (crc16CcittFalse(input) != once) return false;
          if (once < 0 || once > 0xffff) return false;
          if (input.isEmpty && once != 0xffff) return false;
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21903)),
      );
      return const Pass();
    })
    ..add('props/frame-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(7)),
        Gen.tuple2(Gen.u8(), Gen.integer(BigInt.zero, BigInt.from(0xffff))),
        Gen.bytes(0, 64),
      );
      assertProperty(
        gen,
        (t) {
          final frame = Frame(
            flags: t.$1.toInt(),
            messageType: MessageType(t.$2.$1),
            requestId: t.$2.$2.toInt(),
            payload: t.$3,
          );
          final raw = encodeFrame(frame);
          // 5 fixed header bytes + uleb length + payload + 2 CRC.
          if (raw.length !=
              5 + ulebLen(frame.payload.length) + frame.payload.length + 2) {
            return false;
          }
          final back = decodeFrame(raw);
          return back == frame && listsEqual(back.payload, frame.payload);
        },
        PbtOptions(numTests: 400, seed: BigInt.from(21904)),
      );
      return const Pass();
    })
    ..add('props/stream-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(7)),
        Gen.tuple2(Gen.u8(), Gen.integer(BigInt.zero, BigInt.from(0xffff))),
        Gen.bytes(0, 64),
      );
      assertProperty(
        gen,
        (t) {
          final frame = Frame(
            flags: t.$1.toInt(),
            messageType: MessageType(t.$2.$1),
            requestId: t.$2.$2.toInt(),
            payload: t.$3,
          );
          final wire = encodeStreamFrame(frame);
          if (wire.isEmpty || wire.last != 0) return false;
          if (wire.sublist(0, wire.length - 1).contains(0)) return false;
          return decodeStreamFrame(wire) == frame;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21905)),
      );
      return const Pass();
    })
    ..add('props/value-round-trip', (_) {
      final gen = Gen.tuple2(
        Gen.u8(),
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
          Gen.bytes(0, 32),
        ),
      );
      assertProperty(
        gen,
        (t) {
          final tag = t.$1 % 9;
          final n = t.$2.$1.toInt();
          final bytes = t.$2.$2.toList();
          final Value value = switch (tag) {
            0 => const ValueUnit(),
            1 => ValueBool(n.isOdd),
            2 => ValueU8(n & 0xff),
            3 => ValueU16(n & 0xffff),
            4 => ValueU32(n),
            5 => ValueI16((n & 0xffff) - 0x8000),
            6 => ValueHandle(n & 0xffff),
            7 => ValueBytes(bytes),
            _ => ValueString(
                String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
          };
          return decodeValue(encodeValue(value)) == value;
        },
        PbtOptions(numTests: 400, seed: BigInt.from(21906)),
      );
      return const Pass();
    })
    ..add('props/hello-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.tuple2(Gen.u8(), Gen.u8()),
        genName(),
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
      );
      assertProperty(
        gen,
        (t) {
          final hello = Hello(
            minVersion: t.$1.$1,
            maxVersion: t.$1.$2,
            hostName: t.$2,
            hostNonce: t.$3.toInt(),
          );
          return decodeHello(encodeHello(hello)) == hello;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21907)),
      );
      return const Pass();
    })
    ..add('props/hello-ack-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.tuple2(Gen.u8(), genName()),
        Gen.tuple2(genName(), Gen.integer(BigInt.zero, BigInt.from(0xffff))),
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        ),
      );
      assertProperty(
        gen,
        (t) {
          final ack = HelloAck(
            selectedVersion: t.$1.$1,
            boardName: t.$1.$2,
            runtimeName: t.$2.$1,
            hostNonce: t.$3.$1.toInt(),
            boardNonce: t.$3.$2.toInt(),
            maxFramePayload: t.$2.$2.toInt(),
          );
          return decodeHelloAck(encodeHelloAck(ack)) == ack;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21908)),
      );
      return const Pass();
    })
    ..add('props/program-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        Gen.bytes(0, 64),
      );
      assertProperty(
        gen,
        (t) {
          final id = t.$1.toInt();
          final total = t.$2.toInt();
          final begin = ProgramBegin(
            programId: id,
            format: ProgramFormat.bvmModule,
            totalLen: total,
            programCrc32: total ^ 0xa5a5a5a5,
          );
          if (decodeProgramBegin(encodeProgramBegin(begin)) != begin) {
            return false;
          }
          final chunk = ProgramChunk(programId: id, offset: total, bytes: t.$3);
          if (decodeProgramChunk(encodeProgramChunk(chunk)) != chunk) {
            return false;
          }
          return decodeProgramEnd(
                  encodeProgramEnd(ProgramEnd(programId: id))) ==
              ProgramEnd(programId: id);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21909)),
      );
      return const Pass();
    })
    ..add('props/run-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(7)),
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        ),
      );
      assertProperty(
        gen,
        (t) {
          final request = RunRequest(
            programId: t.$1.toInt(),
            flags: t.$2.toInt(),
            instructionBudget: t.$3.$1.toInt(),
            timeBudgetMs: t.$3.$2.toInt(),
          );
          if (decodeRunRequest(encodeRunRequest(request)) != request) {
            return false;
          }
          for (final status in RunStatus.values) {
            final header = RunReportHeader(
              programId: t.$1.toInt(),
              status: status,
              instructionsExecuted: t.$3.$1.toInt(),
              elapsedMs: t.$3.$2.toInt(),
              stackDepth: t.$2.toInt(),
              openHandles: t.$1.toInt() & 0xff,
              returnCount: 0,
            );
            final decoded =
                decodeRunReportHeader(encodeRunReportHeader(header));
            if (decoded.header != header) return false;
            decoded.decoder.finish();
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21910)),
      );
      return const Pass();
    })
    ..add('props/store-error-ping-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0xffff)),
          Gen.integer(BigInt.zero, BigInt.from(2)),
        ),
        Gen.tuple3(
          Gen.integer(BigInt.zero, BigInt.from(0xffff)),
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
          genName(),
        ),
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
      );
      assertProperty(
        gen,
        (t) {
          final store = StoreProgram(
            programId: t.$1.$1.toInt(),
            slot: t.$1.$1.toInt() & 0xff,
            bootPolicy: t.$1.$2.toInt(),
          );
          if (decodeStoreProgram(encodeStoreProgram(store)) != store) {
            return false;
          }
          final error = ErrorPayload(
            code: t.$2.$1.toInt(),
            requestId: t.$1.$1.toInt(),
            programId: t.$2.$1.toInt(),
            bytecodeOffset: t.$2.$2.toInt(),
            message: t.$2.$3,
          );
          if (decodeErrorPayload(encodeErrorPayload(error)) != error) {
            return false;
          }
          final nonce = t.$3.toInt();
          return decodePing(encodePing(Ping(nonce: nonce))) ==
                  Ping(nonce: nonce) &&
              decodePong(encodePong(Pong(nonce: nonce))) == Pong(nonce: nonce);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21911)),
      );
      return const Pass();
    })
    ..add('props/caps-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.tuple2(genName(), genName()),
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
          Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        ),
        Gen.list(0, 4, Gen.tuple2(Gen.u8(), genName())),
      );
      assertProperty(
        gen,
        (t) {
          final caps = [
            for (final c in t.$3)
              CapabilityDescriptor(
                id: c.$1 * 257,
                version: c.$1,
                flags: c.$1 * 3,
                name: c.$2,
              ),
          ];
          final header = CapsReportHeader(
            boardId: t.$1.$1,
            runtimeId: t.$1.$2,
            maxProgramBytes: t.$2.$1.toInt(),
            maxStackValues: t.$2.$2.toInt() & 0xff,
            maxHandles: (t.$2.$2.toInt() >> 8) & 0xff,
            supportsStoreProgram: t.$2.$1.toInt().isOdd,
            capabilityCount: caps.length,
          );
          final bytes = encodeCapsReport(header, caps);
          final decoded = decodeCapsReportHeader(bytes);
          if (decoded.header != header) return false;
          for (final cap in caps) {
            if (decoded.decoder.readCapabilityDescriptor() != cap) {
              return false;
            }
          }
          decoded.decoder.finish();
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21912)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
