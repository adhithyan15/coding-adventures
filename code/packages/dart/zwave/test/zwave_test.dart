/// Reference mirrors and edge census for `coding_adventures_zwave`.
///
/// The `ref/` group transcribes the 13 Rust `#[test]`s one by one
/// (same vectors, same assertions, strengthened to exact error
/// equality where the source uses `matches!`). The remaining groups
/// pin node boundaries, identifier predicates, frame gates, length
/// ceilings, summary folds, all 9 error messages byte-for-byte, and
/// the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_zwave/zwave.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Throws unless [fn] raises the [ZWaveError] equal to [want].
void expectError(void Function() fn, ZWaveError want) {
  try {
    fn();
  } on ZWaveError catch (e) {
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
    ..add('ref/validates-node-id-ranges', (_) {
      expect(NodeId.classic(1) == const NodeIdClassic(1)).toBeTruthy();
      expectError(
        () => NodeId.classic(0),
        const InvalidClassicNodeId(0),
      );
      expect(NodeId.longRange(4000) == const NodeIdLongRange(4000))
          .toBeTruthy();
      expectError(
        () => NodeId.longRange(4001),
        const InvalidLongRangeNodeId(4001),
      );
      return const Pass();
    })
    ..add('ref/serial-frame-round-trips-with-checksum', (_) {
      final frame =
          SerialFrame(SerialFrameType.request, 0x13, [0x02, 0x25, 0x01]);
      final encoded = frame.encode();
      expect(encoded[0] == sof).toBeTruthy();
      expect(SerialFrame.parse(encoded) == frame).toBeTruthy();
      final summary = frame.summary();
      expect(summary ==
              const SerialFrameSummary(
                frameType: SerialFrameType.request,
                functionId: 0x13,
                payloadLen: 3,
              ))
          .toBeTruthy();
      expect(summary.isRequest).toBeTruthy();
      expect(summary.isResponse).toEqual(false);
      expect(summary.hasPayload).toBeTruthy();
      expect(summary.isEmptyPayload).toEqual(false);
      expect(summary.isFunction(0x13)).toBeTruthy();
      expect(summary.isFunction(0x02)).toEqual(false);
      return const Pass();
    })
    ..add('ref/serial-batch-summary-counts', (_) {
      final request =
          SerialFrame(SerialFrameType.request, 0x13, [0x02, 0x25, 0x01]);
      final response = SerialFrame(SerialFrameType.response, 0x02, [0x01]);
      final summary = summarizeSerialFrames([request, response]);
      expect(summary ==
              const SerialFrameBatchSummary(
                frameCount: 2,
                requestFrames: 1,
                responseFrames: 1,
                totalPayloadBytes: 4,
                maxPayloadBytes: 3,
              ))
          .toBeTruthy();
      expect(summary.hasRequests).toBeTruthy();
      expect(summary.hasResponses).toBeTruthy();
      expect(summary.isEmpty).toEqual(false);
      final responseSummary = response.summary();
      expect(responseSummary.payloadLen == 1).toBeTruthy();
      expect(responseSummary.isRequest).toEqual(false);
      expect(responseSummary.isResponse).toBeTruthy();
      expect(responseSummary.isFunction(0x02)).toBeTruthy();
      final emptyResponse = SerialFrame(SerialFrameType.response, 0x15, []);
      expect(emptyResponse.summary().isEmptyPayload).toBeTruthy();
      expect(emptyResponse.summary().hasPayload).toEqual(false);
      return const Pass();
    })
    ..add('ref/checksum-mismatch-is-rejected', (_) {
      final frame = SerialFrame(SerialFrameType.response, 0x02, [0x01, 0x02]);
      final encoded = frame.encode();
      encoded[encoded.length - 1] ^= 0x01;
      final expected = serialChecksum(encoded.sublist(1, encoded.length - 1));
      expectError(
        () => SerialFrame.parse(encoded),
        ChecksumMismatch(
            expected: expected, actual: encoded[encoded.length - 1]),
      );
      return const Pass();
    })
    ..add('ref/region-profiles-mark-long-range', (_) {
      expect(RegionProfile.unitedStates.supportsLongRange).toEqual(false);
      expect(RegionProfile.unitedStatesLongRange.supportsLongRange)
          .toBeTruthy();
      expect(RegionProfile.europeLongRange.bandDescription ==
              'EU Z-Wave Long Range')
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/common-command-class-ids-are-stable', (_) {
      expect(CommandClassId.switchBinary.value == 0x25).toBeTruthy();
      expect(CommandClassId.battery.value == 0x80).toBeTruthy();
      expect(CommandClassId.security2.value == 0x9f).toBeTruthy();
      return const Pass();
    })
    ..add('ref/network-summary-counts-families', (_) {
      final summary = ZWaveNetworkSummary.fromParts(
        RegionProfile.unitedStatesLongRange,
        [NodeId.classic(2), NodeId.longRange(2001)],
        [
          CommandClassId.switchBinary,
          CommandClassId.sensorMultilevel,
          CommandClassId.security2,
        ],
      );
      expect(summary ==
              const ZWaveNetworkSummary(
                region: RegionProfile.unitedStatesLongRange,
                supportsLongRange: true,
                classicNodes: 1,
                longRangeNodes: 1,
                commandClassEntries: 3,
                actuatorCommandClasses: 1,
                sensorCommandClasses: 1,
                securityCommandClasses: 1,
              ))
          .toBeTruthy();
      expect(summary.hasNodes).toBeTruthy();
      expect(summary.hasLongRangeNodes).toBeTruthy();
      expect(summary.hasSecurity).toBeTruthy();
      final empty = ZWaveNetworkSummary.fromParts(
        RegionProfile.europe,
        <NodeId>[],
        <CommandClassId>[],
      );
      expect(empty.supportsLongRange).toEqual(false);
      expect(empty.hasNodes).toEqual(false);
      expect(empty.hasLongRangeNodes).toEqual(false);
      expect(empty.hasSecurity).toEqual(false);
      return const Pass();
    })
    ..add('ref/command-frame-round-trips-short-id', (_) {
      final frame =
          CommandClassFrame(CommandClassId.switchBinary, 0x01, [0xff]);
      final encoded = frame.encode();
      expect(encoded).toEqual([0x25, 0x01, 0xff]);
      expect(CommandClassFrame.parse(encoded) == frame).toBeTruthy();
      return const Pass();
    })
    ..add('ref/command-frame-round-trips-extended-id', (_) {
      final frame =
          CommandClassFrame(const CommandClassId(0xf100), 0x02, [0x01, 0x02]);
      final encoded = frame.encode();
      expect(const CommandClassId(0xf100).encodedLen == 2).toBeTruthy();
      expect(encoded).toEqual([0xf1, 0x00, 0x02, 0x01, 0x02]);
      expect(CommandClassFrame.parse(encoded) == frame).toBeTruthy();
      return const Pass();
    })
    ..add('ref/command-frame-summary-counts', (_) {
      final basic = CommandClassFrame(CommandClassId.basic, 0x01, [0xff]);
      final security2 =
          CommandClassFrame(CommandClassId.security2, 0x02, [0x01, 0x02]);
      final extended =
          CommandClassFrame(const CommandClassId(0xf100), 0x03, [0x55]);
      final summary = summarizeCommandClassFrames([basic, security2, extended]);
      expect(summary ==
              const CommandClassFrameSummary(
                frameCount: 3,
                shortCommandClassFrames: 2,
                extendedCommandClassFrames: 1,
                security2Frames: 1,
                totalPayloadBytes: 4,
                maxPayloadBytes: 2,
              ))
          .toBeTruthy();
      expect(summary.hasExtendedCommandClasses).toBeTruthy();
      expect(summary.hasSecurity2Frames).toBeTruthy();
      expect(summary.isEmpty).toEqual(false);
      return const Pass();
    })
    ..add('ref/readiness-marks-ready-surface', (_) {
      final network = ZWaveNetworkSummary.fromParts(
        RegionProfile.unitedStatesLongRange,
        [NodeId.classic(2), NodeId.longRange(2001)],
        [CommandClassId.switchBinary],
      );
      final security2 =
          CommandClassFrame(CommandClassId.security2, 0x02, [0x01]);
      final commandFrames = summarizeCommandClassFrames([security2]);
      final request =
          SerialFrame(SerialFrameType.request, 0x13, [0x02, 0x25, 0x01]);
      final response = SerialFrame(SerialFrameType.response, 0x02, [0x01]);
      final serialFrames = summarizeSerialFrames([request, response]);
      final readiness = summarizeZwaveControllerReadiness(
          network, commandFrames, serialFrames);
      expect(readiness ==
              ZWaveControllerReadinessSummary(
                network: network,
                commandFrames: commandFrames,
                serialFrames: serialFrames,
                hasNodes: true,
                hasCommandClassCoverage: true,
                hasSerialRequests: true,
                hasSerialResponses: true,
                hasSecurityCoverage: true,
                longRangeRegionMismatch: false,
              ))
          .toBeTruthy();
      expect(readiness.isReady).toBeTruthy();
      expect(readiness.needsNodeDiscovery).toEqual(false);
      expect(readiness.needsCommandClassInterview).toEqual(false);
      expect(readiness.needsSerialProbe).toEqual(false);
      expect(readiness.waitingForSerialResponse).toEqual(false);
      expect(readiness.needsRegionReview).toEqual(false);
      return const Pass();
    })
    ..add('ref/readiness-flags-blocked-surface', (_) {
      final network = ZWaveNetworkSummary.fromParts(
        RegionProfile.unitedStates,
        [NodeId.longRange(2001)],
        <CommandClassId>[],
      );
      final commandFrames = CommandClassFrameSummary.empty();
      final request =
          SerialFrame(SerialFrameType.request, 0x13, [0x02, 0x25, 0x01]);
      final serialFrames = summarizeSerialFrames([request]);
      final readiness = summarizeZwaveControllerReadiness(
          network, commandFrames, serialFrames);
      expect(readiness.isReady).toEqual(false);
      expect(readiness.needsNodeDiscovery).toEqual(false);
      expect(readiness.needsCommandClassInterview).toBeTruthy();
      expect(readiness.needsSerialProbe).toEqual(false);
      expect(readiness.waitingForSerialResponse).toBeTruthy();
      expect(readiness.needsRegionReview).toBeTruthy();
      expect(readiness.hasSecurityCoverage).toEqual(false);
      return const Pass();
    })
    ..add('ref/command-frame-rejects-truncated-bytes', (_) {
      expectError(
        () => CommandClassFrame.parse([0xf1]),
        const Truncated(needed: 2, remaining: 1),
      );
      expectError(
        () => CommandClassFrame.parse([0x25]),
        const Truncated(needed: 2, remaining: 1),
      );
      return const Pass();
    })
    ..add('edge/node-id-boundaries', (_) {
      expect(NodeId.classic(232) == const NodeIdClassic(232)).toBeTruthy();
      expectError(
        () => NodeId.classic(233),
        const InvalidClassicNodeId(233),
      );
      expectError(
        () => NodeId.classic(255),
        const InvalidClassicNodeId(255),
      );
      expectRangeError(() => NodeId.classic(256));
      expectRangeError(() => NodeId.classic(-1));
      expect(NodeId.longRange(1) == const NodeIdLongRange(1)).toBeTruthy();
      expectError(
        () => NodeId.longRange(0),
        const InvalidLongRangeNodeId(0),
      );
      expectError(
        () => NodeId.longRange(4001),
        const InvalidLongRangeNodeId(4001),
      );
      expect(NodeId.longRange(4000) == const NodeIdLongRange(4000))
          .toBeTruthy();
      expectRangeError(() => NodeId.longRange(65536));
      expectRangeError(() => NodeId.longRange(-1));
      expect(const NodeIdClassic(7).isClassic).toBeTruthy();
      expect(const NodeIdClassic(7).isLongRange).toEqual(false);
      expect(const NodeIdLongRange(7).isLongRange).toBeTruthy();
      expect(const NodeIdLongRange(7).isClassic).toEqual(false);
      return const Pass();
    })
    ..add('edge/identity-predicates-and-consts', (_) {
      expect(sof == 0x01).toBeTruthy();
      expect(ack == 0x06).toBeTruthy();
      expect(nak == 0x15).toBeTruthy();
      expect(can == 0x18).toBeTruthy();
      expect(zwaveVersion == '0.1.0').toBeTruthy();
      expect(const HomeId(0x01020304).toBeBytes()).toEqual([1, 2, 3, 4]);
      expectRangeError(() => const HomeId(-1).toBeBytes());
      expectRangeError(() => const HomeId(0x100000000).toBeBytes());
      // Every region reports its band; only the LR pair qualifies.
      const bands = {
        RegionProfile.europe: 'EU sub-GHz',
        RegionProfile.unitedStates: 'US sub-GHz',
        RegionProfile.australiaNewZealand: 'ANZ sub-GHz',
        RegionProfile.hongKong: 'Hong Kong sub-GHz',
        RegionProfile.india: 'India sub-GHz',
        RegionProfile.israel: 'Israel sub-GHz',
        RegionProfile.russia: 'Russia sub-GHz',
        RegionProfile.china: 'China sub-GHz',
        RegionProfile.japan: 'Japan sub-GHz',
        RegionProfile.korea: 'Korea sub-GHz',
        RegionProfile.unitedStatesLongRange: 'US Z-Wave Long Range',
        RegionProfile.europeLongRange: 'EU Z-Wave Long Range',
      };
      expect(bands.length == 12).toBeTruthy();
      for (final entry in bands.entries) {
        expect(entry.key.bandDescription == entry.value).toBeTruthy();
      }
      for (final region in RegionProfile.values) {
        expect(region.supportsLongRange ==
                (region == RegionProfile.unitedStatesLongRange ||
                    region == RegionProfile.europeLongRange))
            .toBeTruthy();
      }
      // Family predicates partition the eight stable ids.
      expect(CommandClassId.basic.value == 0x20).toBeTruthy();
      expect(CommandClassId.switchMultilevel.value == 0x26).toBeTruthy();
      expect(CommandClassId.sensorBinary.value == 0x30).toBeTruthy();
      expect(CommandClassId.sensorMultilevel.value == 0x31).toBeTruthy();
      expect(CommandClassId.doorLock.value == 0x62).toBeTruthy();
      const actuators = [
        CommandClassId.basic,
        CommandClassId.switchBinary,
        CommandClassId.switchMultilevel,
        CommandClassId.doorLock,
      ];
      for (final id in actuators) {
        expect(id.isActuatorClass).toBeTruthy();
        expect(id.isSensorClass).toEqual(false);
        expect(id.isSecurityClass).toEqual(false);
      }
      expect(CommandClassId.sensorBinary.isSensorClass).toBeTruthy();
      expect(CommandClassId.sensorMultilevel.isSensorClass).toBeTruthy();
      expect(CommandClassId.battery.isActuatorClass).toEqual(false);
      expect(CommandClassId.battery.isSensorClass).toEqual(false);
      expect(CommandClassId.battery.isSecurityClass).toEqual(false);
      expect(CommandClassId.security2.isSecurityClass).toBeTruthy();
      expect(const CommandClassId(0x25).isActuatorClass).toBeTruthy();
      expect(const CommandClassId(0x99).isSecurityClass).toEqual(false);
      // Wire width flips at 0x100.
      expect(const CommandClassId(0xff).encodedLen == 1).toBeTruthy();
      expect(const CommandClassId(0x100).encodedLen == 2).toBeTruthy();
      final out = <int>[];
      const CommandClassId(0x25).encodeInto(out);
      const CommandClassId(0xf100).encodeInto(out);
      expect(out).toEqual([0x25, 0xf1, 0x00]);
      expectRangeError(() => const CommandClassId(0x10000).encodeInto([]));
      expectRangeError(() => const CommandClassId(-1).encodeInto([]));
      return const Pass();
    })
    ..add('edge/command-frame-gates', (_) {
      expectError(
        () => CommandClassFrame.parse([]),
        const Truncated(needed: 1, remaining: 0),
      );
      // First byte 0xf0 is the extended threshold.
      final edge = CommandClassFrame.parse([0xf0, 0x00, 0x07]);
      expect(edge.commandClassId == const CommandClassId(0xf000)).toBeTruthy();
      expect(edge.commandId == 0x07).toBeTruthy();
      expect(edge.payload.isEmpty).toBeTruthy();
      final short = CommandClassFrame.parse([0xef, 0x07, 0xaa]);
      expect(short.commandClassId == const CommandClassId(0xef)).toBeTruthy();
      expect(short.payload).toEqual([0xaa]);
      // Extended id without a command byte names offset 3.
      expectError(
        () => CommandClassFrame.parse([0xf1, 0x00]),
        const Truncated(needed: 3, remaining: 2),
      );
      // Payload runs to the end of input.
      final roomy = CommandClassFrame.parse([0x25, 0x01, 1, 2, 3]);
      expect(roomy.payload).toEqual([1, 2, 3]);
      expectRangeError(() => CommandClassFrame.parse([0x25, 0x01, 256]));
      return const Pass();
    })
    ..add('edge/command-id-f0-quirk', (_) {
      // Source-mirrored quirk: ids 0xf0..=0xff encode as one byte
      // (encoded_len keys on <= 0xff) but parse as two (the parser
      // keys on first >= 0xf0), so they do not round-trip.
      final frame = CommandClassFrame(const CommandClassId(0xf0), 0x07, [0xaa]);
      final encoded = frame.encode();
      expect(encoded).toEqual([0xf0, 0x07, 0xaa]);
      final parsed = CommandClassFrame.parse(encoded);
      expect(parsed.commandClassId == const CommandClassId(0xf007))
          .toBeTruthy();
      expect(parsed.commandId == 0xaa).toBeTruthy();
      expect(parsed.payload.isEmpty).toBeTruthy();
      // Twin quirk the other way: 0x0100..=0xefff encode as two
      // bytes but the parser takes only the low first byte.
      final wide = CommandClassFrame(const CommandClassId(0x100), 0x07, [0xaa]);
      expect(wide.encode()).toEqual([0x01, 0x00, 0x07, 0xaa]);
      final wideParsed = CommandClassFrame.parse(wide.encode());
      expect(wideParsed.commandClassId == const CommandClassId(0x01))
          .toBeTruthy();
      expect(wideParsed.commandId == 0x00).toBeTruthy();
      expect(wideParsed.payload).toEqual([0x07, 0xaa]);
      return const Pass();
    })
    ..add('edge/command-frame-ceilings', (_) {
      // Short id + command + 253 payload bytes = 255: fits.
      final full = CommandClassFrame(
          CommandClassId.switchBinary, 0x01, List.filled(253, 7));
      expect(full.encode().length == 255).toBeTruthy();
      // One more byte breaks the ceiling and names the payload.
      final over = CommandClassFrame(
          CommandClassId.switchBinary, 0x01, List.filled(254, 7));
      expectError(
        () => over.encode(),
        const CommandPayloadTooLong(254),
      );
      // Extended ids lose one payload byte to the longer prefix.
      final extFull = CommandClassFrame(
          const CommandClassId(0xf100), 0x02, List.filled(252, 7));
      expect(extFull.encode().length == 255).toBeTruthy();
      final extOver = CommandClassFrame(
          const CommandClassId(0xf100), 0x02, List.filled(253, 7));
      expectError(
        () => extOver.encode(),
        const CommandPayloadTooLong(253),
      );
      expectRangeError(() =>
          CommandClassFrame(CommandClassId.switchBinary, 0x100, []).encode());
      expectRangeError(() =>
          CommandClassFrame(CommandClassId.switchBinary, 0x01, [300]).encode());
      expectRangeError(() =>
          CommandClassFrame(const CommandClassId(0x10000), 0x01, []).encode());
      return const Pass();
    })
    ..add('edge/serial-frame-gates', (_) {
      expectError(
        () => SerialFrame.parse([1, 6, 0, 0x13]),
        const Truncated(needed: 5, remaining: 4),
      );
      expectError(
        () => SerialFrame.parse([0x06, 6, 0, 0x13, 0]),
        const MissingStartOfFrame(0x06),
      );
      for (final len in [0, 1, 2]) {
        expectError(
          () => SerialFrame.parse([1, len, 0, 0x13, 0]),
          InvalidLength(len),
        );
      }
      // Declared length past the input end names the frame span.
      expectError(
        () => SerialFrame.parse([1, 9, 0, 0x13, 1, 2]),
        const Truncated(needed: 11, remaining: 6),
      );
      // Trailing bytes past the frame are ignored.
      final frame = SerialFrame(SerialFrameType.request, 0x13, [0x02]);
      final padded = [...frame.encode(), 0xde, 0xad];
      expect(SerialFrame.parse(padded) == frame).toBeTruthy();
      // Empty payloads round-trip with length 3.
      final bare = SerialFrame(SerialFrameType.response, 0x02, []);
      final bareBytes = bare.encode();
      expect(bareBytes[1] == 3).toBeTruthy();
      expect(SerialFrame.parse(bareBytes) == bare).toBeTruthy();
      expectRangeError(() => SerialFrame.parse([1, 3, 0, 0x13, 0, 256]));
      return const Pass();
    })
    ..add('edge/serial-frame-type-and-length', (_) {
      // A bad type byte fails after the checksum passes.
      List<int> typed(int type) {
        final body = [3, type, 0x13];
        return [1, ...body, serialChecksum(body)];
      }

      expectError(
        () => SerialFrame.parse(typed(0x02)),
        const InvalidFrameType(0x02),
      );
      expectError(
        () => SerialFrame.parse(typed(0xff)),
        const InvalidFrameType(0xff),
      );
      // Type 0x01 decodes to a response.
      final response = SerialFrame.parse(typed(0x01));
      expect(response.frameType == SerialFrameType.response).toBeTruthy();
      // A 252-byte payload is the longest encodable frame.
      final full =
          SerialFrame(SerialFrameType.request, 0x13, List.filled(252, 9));
      final fullBytes = full.encode();
      expect(fullBytes[1] == 255).toBeTruthy();
      expect(SerialFrame.parse(fullBytes) == full).toBeTruthy();
      final over =
          SerialFrame(SerialFrameType.request, 0x13, List.filled(253, 9));
      expectError(
        () => over.encode(),
        const PayloadTooLong(253),
      );
      expectRangeError(
          () => SerialFrame(SerialFrameType.request, 0x100, []).encode());
      expectRangeError(
          () => SerialFrame(SerialFrameType.request, 0x13, [-1]).encode());
      return const Pass();
    })
    ..add('edge/checksum-shape', (_) {
      expect(serialChecksum([]) == 0xff).toBeTruthy();
      expect(serialChecksum([0xff]) == 0x00).toBeTruthy();
      expect(serialChecksum([6, 0, 0x13, 2, 0x25, 1]) == 0xcc).toBeTruthy();
      // Flipping any covered byte flips the checksum bit.
      final body = [6, 0, 0x13, 2, 0x25, 1];
      for (var i = 0; i < body.length; i++) {
        final mutated = body.toList();
        mutated[i] ^= 0x01;
        expect(serialChecksum(mutated) == serialChecksum(body) ^ 0x01)
            .toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/summary-folds', (_) {
      // Empty folds stay empty.
      expect(CommandClassFrameSummary.empty().isEmpty).toBeTruthy();
      expect(SerialFrameBatchSummary.empty().isEmpty).toBeTruthy();
      expect(summarizeCommandClassFrames([]).frameCount == 0).toBeTruthy();
      expect(summarizeSerialFrames([]).frameCount == 0).toBeTruthy();
      // Max tracks the longest payload, totals accumulate.
      final frames = [
        CommandClassFrame(CommandClassId.basic, 0x01, List.filled(5, 1)),
        CommandClassFrame(CommandClassId.basic, 0x01, List.filled(9, 1)),
        CommandClassFrame(CommandClassId.basic, 0x01, []),
      ];
      final summary = summarizeCommandClassFrames(frames);
      expect(summary.totalPayloadBytes == 14).toBeTruthy();
      expect(summary.maxPayloadBytes == 9).toBeTruthy();
      expect(summary.shortCommandClassFrames == 3).toBeTruthy();
      // Network coverage can come from either side of the OR.
      final bare = ZWaveNetworkSummary.fromParts(
        RegionProfile.europe,
        [NodeId.classic(3)],
        <CommandClassId>[],
      );
      final withFrames = ZWaveControllerReadinessSummary.fromSummaries(
        bare,
        summarizeCommandClassFrames([
          CommandClassFrame(CommandClassId.basic, 0x01, []),
        ]),
        SerialFrameBatchSummary.empty(),
      );
      expect(withFrames.hasCommandClassCoverage).toBeTruthy();
      expect(withFrames.needsCommandClassInterview).toEqual(false);
      expect(withFrames.needsSerialProbe).toBeTruthy();
      expect(withFrames.needsNodeDiscovery).toEqual(false);
      // Security coverage ORs the same way.
      final secure = ZWaveControllerReadinessSummary.fromSummaries(
        ZWaveNetworkSummary.fromParts(
          RegionProfile.europe,
          [NodeId.classic(3)],
          [CommandClassId.security2],
        ),
        CommandClassFrameSummary.empty(),
        SerialFrameBatchSummary.empty(),
      );
      expect(secure.hasSecurityCoverage).toBeTruthy();
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      final probes = <ZWaveError, String>{
        const InvalidClassicNodeId(0): 'invalid classic Z-Wave node id 0',
        const InvalidLongRangeNodeId(4001):
            'invalid Z-Wave Long Range node id 4001',
        const MissingStartOfFrame(0x06): 'expected Z-Wave SOF 0x01, got 0x06',
        const MissingStartOfFrame(0xab): 'expected Z-Wave SOF 0x01, got 0xab',
        const InvalidLength(2): 'invalid Z-Wave frame length 2',
        const InvalidFrameType(0x02): 'invalid Z-Wave frame type 0x02',
        const Truncated(needed: 5, remaining: 4):
            'truncated Z-Wave frame: needed 5 bytes, had 4',
        const PayloadTooLong(253): 'Z-Wave serial payload too long: 253',
        const CommandPayloadTooLong(254):
            'Z-Wave command-class payload too long: 254',
        const ChecksumMismatch(expected: 0xcc, actual: 0xcd):
            'Z-Wave checksum mismatch: expected 0xcc, got 0xcd',
      };
      for (final entry in probes.entries) {
        expect(entry.key.toString() == entry.value).toBeTruthy();
      }
      // Nine variants plus the SOF-padding probe.
      expect(probes.length == 10).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      // Nodes, homes, and classes compare by value.
      expect(const NodeIdClassic(1) == const NodeIdClassic(1)).toBeTruthy();
      expect(const NodeIdClassic(1) == const NodeIdClassic(2)).toEqual(false);
      expect(const NodeIdClassic(1).hashCode == const NodeIdClassic(1).hashCode)
          .toBeTruthy();
      expect(const NodeIdClassic(1) == const NodeIdLongRange(1)).toEqual(false);
      expect(const NodeIdLongRange(1) == const NodeIdLongRange(2))
          .toEqual(false);
      expect(const HomeId(9) == const HomeId(9)).toBeTruthy();
      expect(const HomeId(9) == const HomeId(10)).toEqual(false);
      expect(const HomeId(9).toString() == 'HomeId(9)').toBeTruthy();
      expect(const HomeId(9).hashCode == 9.hashCode).toBeTruthy();
      expect(const NodeIdClassic(1).toString() == 'NodeId.classic(1)')
          .toBeTruthy();
      expect(const NodeIdLongRange(1).toString() == 'NodeId.longRange(1)')
          .toBeTruthy();
      expect(const NodeIdLongRange(1).hashCode == 1.hashCode).toBeTruthy();
      expect(const CommandClassId(0x25) == CommandClassId.switchBinary)
          .toBeTruthy();
      expect(const CommandClassId(0x25).hashCode ==
              CommandClassId.switchBinary.hashCode)
          .toBeTruthy();
      // Frames and summaries render and hash.
      final frame =
          CommandClassFrame(CommandClassId.switchBinary, 0x01, [0xff]);
      expect(frame == frame).toBeTruthy();
      expect(frame.hashCode == frame.hashCode).toBeTruthy();
      expect(frame.toString() ==
              'CommandClassFrame(CommandClassId(37), 1, 1 bytes)')
          .toBeTruthy();
      expect(frame ==
              CommandClassFrame(CommandClassId.switchBinary, 0x01, [0xfe]))
          .toEqual(false);
      expect(frame == 'frame').toEqual(false);
      final serial = SerialFrame(SerialFrameType.request, 0x13, [0x02]);
      expect(serial.toString() ==
              'SerialFrame(SerialFrameType.request, 19, 1 bytes)')
          .toBeTruthy();
      expect(serial.hashCode == serial.hashCode).toBeTruthy();
      expect(serial == SerialFrame(SerialFrameType.response, 0x13, [0x02]))
          .toEqual(false);
      final network = ZWaveNetworkSummary.fromParts(
        RegionProfile.europe,
        [NodeId.classic(2)],
        [CommandClassId.basic],
      );
      expect(network.toString().startsWith('ZWaveNetworkSummary('))
          .toBeTruthy();
      expect(network.hashCode == network.hashCode).toBeTruthy();
      expect(network == network).toBeTruthy();
      final batch = summarizeSerialFrames([serial]);
      expect(batch.toString().startsWith('SerialFrameBatchSummary('))
          .toBeTruthy();
      expect(batch.hashCode == batch.hashCode).toBeTruthy();
      expect(serial.summary().hashCode == serial.summary().hashCode)
          .toBeTruthy();
      expect(serial.summary().toString() ==
              'SerialFrameSummary(SerialFrameType.request, 19, 1 bytes)')
          .toBeTruthy();
      final ccSummary = summarizeCommandClassFrames([frame]);
      expect(ccSummary.toString() ==
              'CommandClassFrameSummary(frames: 1, short: 1, ext: 0)')
          .toBeTruthy();
      final readiness = summarizeZwaveControllerReadiness(
          network, CommandClassFrameSummary.empty(), batch);
      expect(readiness.toString() ==
              'ZWaveControllerReadinessSummary(ready: false)')
          .toBeTruthy();
      expect(readiness.hashCode == readiness.hashCode).toBeTruthy();
      expect(readiness == readiness).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
