/// Seeded properties for `coding_adventures_zwave`, on the in-lane
/// `pbt` engine: node-range models, frame round-trips, parse
/// totality over random and mutated bytes, checksum linearity, and
/// summary fold models rebuilt independently.
library;

import 'dart:io';

import 'package:coding_adventures_zwave/zwave.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

bool modelClassic(int value) => value >= 1 && value <= 232;
bool modelLongRange(int value) => value >= 1 && value <= 4000;

/// Canonical verdict string for serial parse.
String verdictSerial(List<int> bytes) {
  try {
    final f = SerialFrame.parse(bytes);
    return 'ok:${f.frameType}:${f.functionId}:${f.payload.length}';
  } on ZWaveError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

/// Canonical verdict string for command-class parse.
String verdictCommand(List<int> bytes) {
  try {
    final f = CommandClassFrame.parse(bytes);
    return 'ok:${f.commandClassId.value}:${f.commandId}:${f.payload.length}';
  } on ZWaveError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/classic-range-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xff)),
        (v) {
          final value = v.toInt();
          var threw = false;
          try {
            NodeId.classic(value);
          } on InvalidClassicNodeId {
            threw = true;
          }
          return threw == !modelClassic(value);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21701)),
      );
      return const Pass();
    })
    ..add('props/long-range-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        (v) {
          final value = v.toInt();
          var threw = false;
          try {
            NodeId.longRange(value);
          } on InvalidLongRangeNodeId {
            threw = true;
          }
          return threw == !modelLongRange(value);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21702)),
      );
      return const Pass();
    })
    ..add('props/serial-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.boolean(),
        Gen.u8(),
        Gen.list(0, 40, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final frame = SerialFrame(
            t.$1 ? SerialFrameType.request : SerialFrameType.response,
            t.$2,
            t.$3,
          );
          final bytes = frame.encode();
          if (bytes[0] != sof || bytes[1] != t.$3.length + 3) {
            return false;
          }
          if (bytes[bytes.length - 1] !=
              serialChecksum(bytes.sublist(1, bytes.length - 1))) {
            return false;
          }
          return SerialFrame.parse(bytes) == frame;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21703)),
      );
      return const Pass();
    })
    ..add('props/command-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.u8(),
        Gen.list(0, 40, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          var code = t.$1.toInt();
          // Only 0x00..=0xef and 0xf000..=0xffff round-trip: the
          // middle zones diverge by design (pinned in
          // edge/command-id-f0-quirk), so fold them up.
          if (code >= 0xf0 && code <= 0xefff) {
            code = 0xf000 | (code & 0xfff);
          }
          final id = CommandClassId(code);
          final frame = CommandClassFrame(id, t.$2, t.$3);
          final bytes = frame.encode();
          if (bytes.length != id.encodedLen + 1 + t.$3.length) {
            return false;
          }
          return CommandClassFrame.parse(bytes) == frame;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21704)),
      );
      return const Pass();
    })
    ..add('props/parse-totality-and-determinism', (_) {
      assertProperty(
        Gen.bytes(0, 120),
        (input) {
          final bytes = input.toList();
          final first = '${verdictSerial(bytes)}/${verdictCommand(bytes)}';
          if ('${verdictSerial(bytes)}/${verdictCommand(bytes)}' != first) {
            return false;
          }
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21705)),
      );
      return const Pass();
    })
    ..add('props/checksum-linearity', (_) {
      assertProperty(
        Gen.tuple2(Gen.bytes(0, 60), Gen.u8()),
        (t) {
          final bytes = t.$1.toList();
          final base = serialChecksum(bytes);
          // XOR-ing one byte flips exactly that bit in the fold.
          for (var i = 0; i < bytes.length; i++) {
            final mutated = bytes.toList();
            mutated[i] ^= t.$2;
            if (serialChecksum(mutated) != (base ^ t.$2)) {
              return false;
            }
          }
          // A doubled input always folds back to the seed.
          return serialChecksum([...bytes, ...bytes]) == 0xff;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21706)),
      );
      return const Pass();
    })
    ..add('props/summary-fold-models', (_) {
      final gen = Gen.tuple2(
        Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(1))),
        Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(0xffff))),
      );
      assertProperty(
        gen,
        (t) {
          final nodes = [
            for (final n in t.$1)
              n.toInt() == 0 ? NodeId.classic(5) : NodeId.longRange(100),
          ];
          final classes = [
            for (final c in t.$2) CommandClassId(c.toInt()),
          ];
          final summary = ZWaveNetworkSummary.fromParts(
            RegionProfile.europe,
            nodes,
            classes,
          );
          final classic = t.$1.where((n) => n.toInt() == 0).length;
          if (summary.classicNodes != classic) return false;
          if (summary.longRangeNodes != t.$1.length - classic) {
            return false;
          }
          if (summary.commandClassEntries != classes.length) {
            return false;
          }
          final actuators = classes.where((c) => c.isActuatorClass).length;
          final sensors = classes.where((c) => c.isSensorClass).length;
          final security = classes.where((c) => c.isSecurityClass).length;
          return summary.actuatorCommandClasses == actuators &&
              summary.sensorCommandClasses == sensors &&
              summary.securityCommandClasses == security &&
              summary.hasNodes == nodes.isNotEmpty;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21707)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
