/// Z-Wave identifier, region, and Serial API frame primitives.
///
/// Transcribed from the Rust `zwave-core` crate: the same identity
/// model, the same frame codecs with the same gates in the same
/// order, the same summary folds, and the same 9-variant error
/// vocabulary with byte-exact messages.
library;

/// Crate version this lane mirrors.
const String zwaveVersion = '0.1.0';

/// Start-of-frame byte.
const int sof = 0x01;

/// Acknowledgement byte.
const int ack = 0x06;

/// Negative-acknowledgement byte.
const int nak = 0x15;

/// Cancel byte.
const int can = 0x18;

/// A Z-Wave home id (a passive u32 carrier; [toBeBytes] checks range).
final class HomeId {
  const HomeId(this.value);

  final int value;

  /// The big-endian bytes; throws [RangeError] outside the u32 range.
  List<int> toBeBytes() {
    if (value < 0 || value > 0xffffffff) {
      throw RangeError('home id $value out of the u32 range');
    }
    return [
      (value >> 24) & 0xff,
      (value >> 16) & 0xff,
      (value >> 8) & 0xff,
      value & 0xff,
    ];
  }

  @override
  bool operator ==(Object other) => other is HomeId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'HomeId($value)';
}

/// A Z-Wave node id: classic (u8) or Long Range (u16).
sealed class NodeId {
  const NodeId();

  /// Builds a classic id; throws [RangeError] outside the u8 range
  /// and [InvalidClassicNodeId] for 0 or above 232.
  factory NodeId.classic(int value) {
    if (value < 0 || value > 0xff) {
      throw RangeError('classic node id $value out of the u8 range');
    }
    if (value == 0 || value > 232) {
      throw InvalidClassicNodeId(value);
    }
    return NodeIdClassic(value);
  }

  /// Builds a Long Range id; throws [RangeError] outside the u16
  /// range and [InvalidLongRangeNodeId] outside 1..4000.
  factory NodeId.longRange(int value) {
    if (value < 0 || value > 0xffff) {
      throw RangeError('long-range node id $value out of the u16 range');
    }
    if (value < 1 || value > 4000) {
      throw InvalidLongRangeNodeId(value);
    }
    return NodeIdLongRange(value);
  }

  bool get isClassic;
  bool get isLongRange;
}

/// A classic node id (1..232).
final class NodeIdClassic extends NodeId {
  const NodeIdClassic(this.value);

  final int value;

  @override
  bool get isClassic => true;

  @override
  bool get isLongRange => false;

  @override
  bool operator ==(Object other) =>
      other is NodeIdClassic && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'NodeId.classic($value)';
}

/// A Long Range node id (1..4000).
final class NodeIdLongRange extends NodeId {
  const NodeIdLongRange(this.value);

  final int value;

  @override
  bool get isClassic => false;

  @override
  bool get isLongRange => true;

  @override
  bool operator ==(Object other) =>
      other is NodeIdLongRange && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'NodeId.longRange($value)';
}

/// A Z-Wave regional radio profile.
enum RegionProfile {
  europe,
  unitedStates,
  australiaNewZealand,
  hongKong,
  india,
  israel,
  russia,
  china,
  japan,
  korea,
  unitedStatesLongRange,
  europeLongRange;

  /// The human band description.
  String get bandDescription => switch (this) {
        RegionProfile.europe => 'EU sub-GHz',
        RegionProfile.unitedStates => 'US sub-GHz',
        RegionProfile.australiaNewZealand => 'ANZ sub-GHz',
        RegionProfile.hongKong => 'Hong Kong sub-GHz',
        RegionProfile.india => 'India sub-GHz',
        RegionProfile.israel => 'Israel sub-GHz',
        RegionProfile.russia => 'Russia sub-GHz',
        RegionProfile.china => 'China sub-GHz',
        RegionProfile.japan => 'Japan sub-GHz',
        RegionProfile.korea => 'Korea sub-GHz',
        RegionProfile.unitedStatesLongRange => 'US Z-Wave Long Range',
        RegionProfile.europeLongRange => 'EU Z-Wave Long Range',
      };

  /// True for the two Long Range regions.
  bool get supportsLongRange => switch (this) {
        RegionProfile.unitedStatesLongRange ||
        RegionProfile.europeLongRange =>
          true,
        _ => false,
      };
}

/// A Z-Wave command class id (a passive u16 carrier; [encodeInto]
/// checks range).
final class CommandClassId {
  const CommandClassId(this.value);

  static const CommandClassId basic = CommandClassId(0x20);
  static const CommandClassId switchBinary = CommandClassId(0x25);
  static const CommandClassId switchMultilevel = CommandClassId(0x26);
  static const CommandClassId sensorBinary = CommandClassId(0x30);
  static const CommandClassId sensorMultilevel = CommandClassId(0x31);
  static const CommandClassId doorLock = CommandClassId(0x62);
  static const CommandClassId battery = CommandClassId(0x80);
  static const CommandClassId security2 = CommandClassId(0x9f);

  final int value;

  /// The wire length: 1 byte up to 0xff, else 2 big-endian bytes.
  int get encodedLen => value <= 0xff ? 1 : 2;

  /// Appends the wire encoding to [out]; throws [RangeError]
  /// outside the u16 range.
  void encodeInto(List<int> out) {
    if (value < 0 || value > 0xffff) {
      throw RangeError('command class id $value out of the u16 range');
    }
    if (value <= 0xff) {
      out.add(value);
    } else {
      out
        ..add((value >> 8) & 0xff)
        ..add(value & 0xff);
    }
  }

  /// True for basic, switch-binary, switch-multilevel, door-lock.
  bool get isActuatorClass =>
      this == basic ||
      this == switchBinary ||
      this == switchMultilevel ||
      this == doorLock;

  /// True for sensor-binary and sensor-multilevel.
  bool get isSensorClass => this == sensorBinary || this == sensorMultilevel;

  /// True for security-2.
  bool get isSecurityClass => this == security2;

  @override
  bool operator ==(Object other) =>
      other is CommandClassId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CommandClassId($value)';
}

/// Node and command-class counts for one region.
final class ZWaveNetworkSummary {
  const ZWaveNetworkSummary({
    required this.region,
    required this.supportsLongRange,
    required this.classicNodes,
    required this.longRangeNodes,
    required this.commandClassEntries,
    required this.actuatorCommandClasses,
    required this.sensorCommandClasses,
    required this.securityCommandClasses,
  });

  /// Folds [nodes] and [commandClasses] into counts for [region].
  factory ZWaveNetworkSummary.fromParts(
    RegionProfile region,
    Iterable<NodeId> nodes,
    Iterable<CommandClassId> commandClasses,
  ) {
    var classicNodes = 0;
    var longRangeNodes = 0;
    for (final node in nodes) {
      if (node.isLongRange) {
        longRangeNodes += 1;
      } else {
        classicNodes += 1;
      }
    }
    var commandClassEntries = 0;
    var actuatorCommandClasses = 0;
    var sensorCommandClasses = 0;
    var securityCommandClasses = 0;
    for (final commandClass in commandClasses) {
      commandClassEntries += 1;
      if (commandClass.isActuatorClass) {
        actuatorCommandClasses += 1;
      }
      if (commandClass.isSensorClass) {
        sensorCommandClasses += 1;
      }
      if (commandClass.isSecurityClass) {
        securityCommandClasses += 1;
      }
    }
    return ZWaveNetworkSummary(
      region: region,
      supportsLongRange: region.supportsLongRange,
      classicNodes: classicNodes,
      longRangeNodes: longRangeNodes,
      commandClassEntries: commandClassEntries,
      actuatorCommandClasses: actuatorCommandClasses,
      sensorCommandClasses: sensorCommandClasses,
      securityCommandClasses: securityCommandClasses,
    );
  }

  final RegionProfile region;
  final bool supportsLongRange;
  final int classicNodes;
  final int longRangeNodes;
  final int commandClassEntries;
  final int actuatorCommandClasses;
  final int sensorCommandClasses;
  final int securityCommandClasses;

  bool get hasNodes => classicNodes + longRangeNodes > 0;
  bool get hasLongRangeNodes => longRangeNodes > 0;
  bool get hasSecurity => securityCommandClasses > 0;

  @override
  bool operator ==(Object other) =>
      other is ZWaveNetworkSummary &&
      other.region == region &&
      other.supportsLongRange == supportsLongRange &&
      other.classicNodes == classicNodes &&
      other.longRangeNodes == longRangeNodes &&
      other.commandClassEntries == commandClassEntries &&
      other.actuatorCommandClasses == actuatorCommandClasses &&
      other.sensorCommandClasses == sensorCommandClasses &&
      other.securityCommandClasses == securityCommandClasses;

  @override
  int get hashCode => Object.hash(
        region,
        supportsLongRange,
        classicNodes,
        longRangeNodes,
        commandClassEntries,
        actuatorCommandClasses,
        sensorCommandClasses,
        securityCommandClasses,
      );

  @override
  String toString() => 'ZWaveNetworkSummary($region, '
      'classic: $classicNodes, lr: $longRangeNodes, '
      'cc: $commandClassEntries)';
}

/// One command-class frame: id, command, and uninterpreted payload.
final class CommandClassFrame {
  const CommandClassFrame(this.commandClassId, this.commandId, this.payload);

  final CommandClassId commandClassId;
  final int commandId;
  final List<int> payload;

  /// Parses a frame; throws [Truncated] when the id or command byte
  /// is missing and [RangeError] for out-of-range input bytes.
  factory CommandClassFrame.parse(List<int> bytes) {
    _checkBytes(bytes);
    final parsed = _parseCommandClassId(bytes);
    final commandClassId = parsed.$1;
    final commandIdOffset = parsed.$2;
    if (commandIdOffset >= bytes.length) {
      throw Truncated(needed: commandIdOffset + 1, remaining: bytes.length);
    }
    final commandId = bytes[commandIdOffset];
    final payload = bytes.sublist(commandIdOffset + 1);
    return CommandClassFrame(commandClassId, commandId, payload);
  }

  /// Encodes the frame; throws [CommandPayloadTooLong] past 255
  /// total bytes and [RangeError] for out-of-range fields.
  List<int> encode() {
    // NOTE: the source guards the length sum with checked_add, which
    // is unobservable (same error either way); unbounded Dart ints
    // need only the 255 ceiling below.
    if (commandId < 0 || commandId > 0xff) {
      throw RangeError('command id $commandId out of the u8 range');
    }
    _checkBytes(payload);
    final len = commandClassId.encodedLen + 1 + payload.length;
    if (len > 0xff) {
      throw CommandPayloadTooLong(payload.length);
    }
    final out = <int>[];
    commandClassId.encodeInto(out);
    out.add(commandId);
    out.addAll(payload);
    return out;
  }

  @override
  bool operator ==(Object other) =>
      other is CommandClassFrame &&
      other.commandClassId == commandClassId &&
      other.commandId == commandId &&
      _intsEqual(other.payload, payload);

  @override
  int get hashCode =>
      Object.hash(commandClassId, commandId, Object.hashAll(payload));

  @override
  String toString() =>
      'CommandClassFrame($commandClassId, $commandId, ${payload.length} bytes)';
}

bool _intsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

void _checkBytes(List<int> bytes) {
  for (final byte in bytes) {
    if (byte < 0 || byte > 255) {
      throw RangeError('byte $byte out of the 0-255 range');
    }
  }
}

(CommandClassId, int) _parseCommandClassId(List<int> bytes) {
  if (bytes.isEmpty) {
    throw const Truncated(needed: 1, remaining: 0);
  }
  final first = bytes[0];
  if (first >= 0xf0) {
    if (bytes.length < 2) {
      throw Truncated(needed: 2, remaining: bytes.length);
    }
    return (CommandClassId((first << 8) | bytes[1]), 2);
  }
  return (CommandClassId(first), 1);
}

/// Counts over command-class frames.
final class CommandClassFrameSummary {
  const CommandClassFrameSummary({
    required this.frameCount,
    required this.shortCommandClassFrames,
    required this.extendedCommandClassFrames,
    required this.security2Frames,
    required this.totalPayloadBytes,
    required this.maxPayloadBytes,
  });

  /// The empty summary.
  factory CommandClassFrameSummary.empty() => const CommandClassFrameSummary(
        frameCount: 0,
        shortCommandClassFrames: 0,
        extendedCommandClassFrames: 0,
        security2Frames: 0,
        totalPayloadBytes: 0,
        maxPayloadBytes: 0,
      );

  /// Folds [frames] into counts.
  factory CommandClassFrameSummary.fromFrames(
      Iterable<CommandClassFrame> frames) {
    var frameCount = 0;
    var shortCommandClassFrames = 0;
    var extendedCommandClassFrames = 0;
    var security2Frames = 0;
    var totalPayloadBytes = 0;
    var maxPayloadBytes = 0;
    for (final frame in frames) {
      frameCount += 1;
      if (frame.commandClassId.encodedLen == 1) {
        shortCommandClassFrames += 1;
      } else {
        extendedCommandClassFrames += 1;
      }
      if (frame.commandClassId == CommandClassId.security2) {
        security2Frames += 1;
      }
      totalPayloadBytes += frame.payload.length;
      if (frame.payload.length > maxPayloadBytes) {
        maxPayloadBytes = frame.payload.length;
      }
    }
    return CommandClassFrameSummary(
      frameCount: frameCount,
      shortCommandClassFrames: shortCommandClassFrames,
      extendedCommandClassFrames: extendedCommandClassFrames,
      security2Frames: security2Frames,
      totalPayloadBytes: totalPayloadBytes,
      maxPayloadBytes: maxPayloadBytes,
    );
  }

  final int frameCount;
  final int shortCommandClassFrames;
  final int extendedCommandClassFrames;
  final int security2Frames;
  final int totalPayloadBytes;
  final int maxPayloadBytes;

  bool get hasExtendedCommandClasses => extendedCommandClassFrames > 0;
  bool get hasSecurity2Frames => security2Frames > 0;
  bool get isEmpty => frameCount == 0;

  @override
  bool operator ==(Object other) =>
      other is CommandClassFrameSummary &&
      other.frameCount == frameCount &&
      other.shortCommandClassFrames == shortCommandClassFrames &&
      other.extendedCommandClassFrames == extendedCommandClassFrames &&
      other.security2Frames == security2Frames &&
      other.totalPayloadBytes == totalPayloadBytes &&
      other.maxPayloadBytes == maxPayloadBytes;

  @override
  int get hashCode => Object.hash(
        frameCount,
        shortCommandClassFrames,
        extendedCommandClassFrames,
        security2Frames,
        totalPayloadBytes,
        maxPayloadBytes,
      );

  @override
  String toString() => 'CommandClassFrameSummary(frames: $frameCount, '
      'short: $shortCommandClassFrames, ext: $extendedCommandClassFrames)';
}

/// Folds [frames] into a [CommandClassFrameSummary].
CommandClassFrameSummary summarizeCommandClassFrames(
        Iterable<CommandClassFrame> frames) =>
    CommandClassFrameSummary.fromFrames(frames);

/// A serial frame direction: host request or controller response.
enum SerialFrameType {
  request,
  response;

  static SerialFrameType _fromByte(int byte) => switch (byte) {
        0x00 => SerialFrameType.request,
        0x01 => SerialFrameType.response,
        _ => throw InvalidFrameType(byte),
      };

  int get _asByte => switch (this) {
        SerialFrameType.request => 0x00,
        SerialFrameType.response => 0x01,
      };
}

/// One checksummed controller serial frame.
final class SerialFrame {
  const SerialFrame(this.frameType, this.functionId, this.payload);

  final SerialFrameType frameType;
  final int functionId;
  final List<int> payload;

  /// Parses a frame; trailing bytes past the frame are ignored.
  /// Throws [RangeError] for out-of-range input bytes.
  factory SerialFrame.parse(List<int> bytes) {
    _checkBytes(bytes);
    if (bytes.length < 5) {
      throw Truncated(needed: 5, remaining: bytes.length);
    }
    if (bytes[0] != sof) {
      throw MissingStartOfFrame(bytes[0]);
    }
    final len = bytes[1];
    if (len < 3) {
      throw InvalidLength(len);
    }
    final frameLen = len + 2;
    if (bytes.length < frameLen) {
      throw Truncated(needed: frameLen, remaining: bytes.length);
    }
    final checksum = bytes[frameLen - 1];
    final expected = serialChecksum(bytes.sublist(1, frameLen - 1));
    if (checksum != expected) {
      throw ChecksumMismatch(expected: expected, actual: checksum);
    }
    final frameType = SerialFrameType._fromByte(bytes[2]);
    final functionId = bytes[3];
    final payload = bytes.sublist(4, frameLen - 1);
    return SerialFrame(frameType, functionId, payload);
  }

  /// Encodes the frame; throws [PayloadTooLong] past 255 length
  /// bytes and [RangeError] for out-of-range fields.
  List<int> encode() {
    // NOTE: as with command frames, the source's checked_add is
    // unobservable; only the 255 ceiling below can fire.
    if (functionId < 0 || functionId > 0xff) {
      throw RangeError('function id $functionId out of the u8 range');
    }
    _checkBytes(payload);
    final len = payload.length + 3;
    if (len > 0xff) {
      throw PayloadTooLong(payload.length);
    }
    final out = <int>[sof, len, frameType._asByte, functionId];
    out.addAll(payload);
    out.add(serialChecksum(out.sublist(1)));
    return out;
  }

  /// The one-line summary of this frame.
  SerialFrameSummary summary() => SerialFrameSummary.fromFrame(this);

  @override
  bool operator ==(Object other) =>
      other is SerialFrame &&
      other.frameType == frameType &&
      other.functionId == functionId &&
      _intsEqual(other.payload, payload);

  @override
  int get hashCode =>
      Object.hash(frameType, functionId, Object.hashAll(payload));

  @override
  String toString() =>
      'SerialFrame($frameType, $functionId, ${payload.length} bytes)';
}

/// The direction, function, and payload length of one frame.
final class SerialFrameSummary {
  const SerialFrameSummary({
    required this.frameType,
    required this.functionId,
    required this.payloadLen,
  });

  /// Summarizes [frame].
  factory SerialFrameSummary.fromFrame(SerialFrame frame) => SerialFrameSummary(
        frameType: frame.frameType,
        functionId: frame.functionId,
        payloadLen: frame.payload.length,
      );

  final SerialFrameType frameType;
  final int functionId;
  final int payloadLen;

  bool get isRequest => frameType == SerialFrameType.request;
  bool get isResponse => frameType == SerialFrameType.response;
  bool get hasPayload => payloadLen > 0;
  bool isFunction(int functionId) => this.functionId == functionId;
  bool get isEmptyPayload => payloadLen == 0;

  @override
  bool operator ==(Object other) =>
      other is SerialFrameSummary &&
      other.frameType == frameType &&
      other.functionId == functionId &&
      other.payloadLen == payloadLen;

  @override
  int get hashCode => Object.hash(frameType, functionId, payloadLen);

  @override
  String toString() =>
      'SerialFrameSummary($frameType, $functionId, $payloadLen bytes)';
}

/// Counts over serial frames.
final class SerialFrameBatchSummary {
  const SerialFrameBatchSummary({
    required this.frameCount,
    required this.requestFrames,
    required this.responseFrames,
    required this.totalPayloadBytes,
    required this.maxPayloadBytes,
  });

  /// The empty summary.
  factory SerialFrameBatchSummary.empty() => const SerialFrameBatchSummary(
        frameCount: 0,
        requestFrames: 0,
        responseFrames: 0,
        totalPayloadBytes: 0,
        maxPayloadBytes: 0,
      );

  /// Folds [frames] into counts.
  factory SerialFrameBatchSummary.fromFrames(Iterable<SerialFrame> frames) {
    var frameCount = 0;
    var requestFrames = 0;
    var responseFrames = 0;
    var totalPayloadBytes = 0;
    var maxPayloadBytes = 0;
    for (final frame in frames) {
      frameCount += 1;
      if (frame.frameType == SerialFrameType.request) {
        requestFrames += 1;
      } else {
        responseFrames += 1;
      }
      totalPayloadBytes += frame.payload.length;
      if (frame.payload.length > maxPayloadBytes) {
        maxPayloadBytes = frame.payload.length;
      }
    }
    return SerialFrameBatchSummary(
      frameCount: frameCount,
      requestFrames: requestFrames,
      responseFrames: responseFrames,
      totalPayloadBytes: totalPayloadBytes,
      maxPayloadBytes: maxPayloadBytes,
    );
  }

  final int frameCount;
  final int requestFrames;
  final int responseFrames;
  final int totalPayloadBytes;
  final int maxPayloadBytes;

  bool get hasRequests => requestFrames > 0;
  bool get hasResponses => responseFrames > 0;
  bool get isEmpty => frameCount == 0;

  @override
  bool operator ==(Object other) =>
      other is SerialFrameBatchSummary &&
      other.frameCount == frameCount &&
      other.requestFrames == requestFrames &&
      other.responseFrames == responseFrames &&
      other.totalPayloadBytes == totalPayloadBytes &&
      other.maxPayloadBytes == maxPayloadBytes;

  @override
  int get hashCode => Object.hash(
        frameCount,
        requestFrames,
        responseFrames,
        totalPayloadBytes,
        maxPayloadBytes,
      );

  @override
  String toString() => 'SerialFrameBatchSummary(frames: $frameCount, '
      'req: $requestFrames, resp: $responseFrames)';
}

/// Folds [frames] into a [SerialFrameBatchSummary].
SerialFrameBatchSummary summarizeSerialFrames(Iterable<SerialFrame> frames) =>
    SerialFrameBatchSummary.fromFrames(frames);

/// Controller readiness folded from the three summaries.
final class ZWaveControllerReadinessSummary {
  const ZWaveControllerReadinessSummary({
    required this.network,
    required this.commandFrames,
    required this.serialFrames,
    required this.hasNodes,
    required this.hasCommandClassCoverage,
    required this.hasSerialRequests,
    required this.hasSerialResponses,
    required this.hasSecurityCoverage,
    required this.longRangeRegionMismatch,
  });

  /// Folds the three summaries into readiness predicates.
  factory ZWaveControllerReadinessSummary.fromSummaries(
    ZWaveNetworkSummary network,
    CommandClassFrameSummary commandFrames,
    SerialFrameBatchSummary serialFrames,
  ) {
    final hasNodes = network.hasNodes;
    final hasCommandClassCoverage =
        network.commandClassEntries > 0 || !commandFrames.isEmpty;
    final hasSerialRequests = serialFrames.hasRequests;
    final hasSerialResponses = serialFrames.hasResponses;
    final hasSecurityCoverage =
        network.hasSecurity || commandFrames.hasSecurity2Frames;
    final longRangeRegionMismatch =
        network.hasLongRangeNodes && !network.supportsLongRange;
    return ZWaveControllerReadinessSummary(
      network: network,
      commandFrames: commandFrames,
      serialFrames: serialFrames,
      hasNodes: hasNodes,
      hasCommandClassCoverage: hasCommandClassCoverage,
      hasSerialRequests: hasSerialRequests,
      hasSerialResponses: hasSerialResponses,
      hasSecurityCoverage: hasSecurityCoverage,
      longRangeRegionMismatch: longRangeRegionMismatch,
    );
  }

  final ZWaveNetworkSummary network;
  final CommandClassFrameSummary commandFrames;
  final SerialFrameBatchSummary serialFrames;
  final bool hasNodes;
  final bool hasCommandClassCoverage;
  final bool hasSerialRequests;
  final bool hasSerialResponses;
  final bool hasSecurityCoverage;
  final bool longRangeRegionMismatch;

  bool get isReady =>
      hasNodes &&
      hasCommandClassCoverage &&
      hasSerialRequests &&
      hasSerialResponses &&
      !longRangeRegionMismatch;
  bool get needsNodeDiscovery => !hasNodes;
  bool get needsCommandClassInterview => hasNodes && !hasCommandClassCoverage;
  bool get needsSerialProbe => !hasSerialRequests;
  bool get waitingForSerialResponse => hasSerialRequests && !hasSerialResponses;
  bool get needsRegionReview => longRangeRegionMismatch;

  @override
  bool operator ==(Object other) =>
      other is ZWaveControllerReadinessSummary &&
      other.network == network &&
      other.commandFrames == commandFrames &&
      other.serialFrames == serialFrames &&
      other.hasNodes == hasNodes &&
      other.hasCommandClassCoverage == hasCommandClassCoverage &&
      other.hasSerialRequests == hasSerialRequests &&
      other.hasSerialResponses == hasSerialResponses &&
      other.hasSecurityCoverage == hasSecurityCoverage &&
      other.longRangeRegionMismatch == longRangeRegionMismatch;

  @override
  int get hashCode => Object.hash(
        network,
        commandFrames,
        serialFrames,
        hasNodes,
        hasCommandClassCoverage,
        hasSerialRequests,
        hasSerialResponses,
        hasSecurityCoverage,
        longRangeRegionMismatch,
      );

  @override
  String toString() => 'ZWaveControllerReadinessSummary(ready: $isReady)';
}

/// Folds the three summaries into readiness.
ZWaveControllerReadinessSummary summarizeZwaveControllerReadiness(
  ZWaveNetworkSummary network,
  CommandClassFrameSummary commandFrames,
  SerialFrameBatchSummary serialFrames,
) =>
    ZWaveControllerReadinessSummary.fromSummaries(
        network, commandFrames, serialFrames);

/// The serial checksum: XOR of [bytes] folded from 0xff.
int serialChecksum(List<int> bytes) {
  var acc = 0xff;
  for (final byte in bytes) {
    acc ^= byte;
  }
  return acc;
}

/// Base of the 9-variant Z-Wave failure vocabulary. [toString]
/// mirrors the Rust `Display` text byte-for-byte; [debugName] is the
/// variant name.
sealed class ZWaveError implements Exception {
  const ZWaveError();

  String get debugName;
}

/// A classic node id outside 1..232.
final class InvalidClassicNodeId extends ZWaveError {
  const InvalidClassicNodeId(this.value);

  final int value;

  @override
  String get debugName => 'InvalidClassicNodeId';

  @override
  bool operator ==(Object other) =>
      other is InvalidClassicNodeId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'invalid classic Z-Wave node id $value';
}

/// A Long Range node id outside 1..4000.
final class InvalidLongRangeNodeId extends ZWaveError {
  const InvalidLongRangeNodeId(this.value);

  final int value;

  @override
  String get debugName => 'InvalidLongRangeNodeId';

  @override
  bool operator ==(Object other) =>
      other is InvalidLongRangeNodeId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'invalid Z-Wave Long Range node id $value';
}

/// The first byte was not SOF.
final class MissingStartOfFrame extends ZWaveError {
  const MissingStartOfFrame(this.value);

  final int value;

  @override
  String get debugName => 'MissingStartOfFrame';

  @override
  bool operator ==(Object other) =>
      other is MissingStartOfFrame && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() =>
      'expected Z-Wave SOF 0x01, got 0x${value.toRadixString(16).padLeft(2, '0')}';
}

/// A serial length byte below 3.
final class InvalidLength extends ZWaveError {
  const InvalidLength(this.value);

  final int value;

  @override
  String get debugName => 'InvalidLength';

  @override
  bool operator ==(Object other) =>
      other is InvalidLength && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'invalid Z-Wave frame length $value';
}

/// A frame type byte other than 0x00/0x01.
final class InvalidFrameType extends ZWaveError {
  const InvalidFrameType(this.value);

  final int value;

  @override
  String get debugName => 'InvalidFrameType';

  @override
  bool operator ==(Object other) =>
      other is InvalidFrameType && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() =>
      'invalid Z-Wave frame type 0x${value.toRadixString(16).padLeft(2, '0')}';
}

/// Fewer bytes than the frame needs.
final class Truncated extends ZWaveError {
  const Truncated({required this.needed, required this.remaining});

  final int needed;
  final int remaining;

  @override
  String get debugName => 'Truncated';

  @override
  bool operator ==(Object other) =>
      other is Truncated &&
      other.needed == needed &&
      other.remaining == remaining;

  @override
  int get hashCode => Object.hash(needed, remaining);

  @override
  String toString() =>
      'truncated Z-Wave frame: needed $needed bytes, had $remaining';
}

/// A serial payload past the 255 length ceiling.
final class PayloadTooLong extends ZWaveError {
  const PayloadTooLong(this.length);

  final int length;

  @override
  String get debugName => 'PayloadTooLong';

  @override
  bool operator ==(Object other) =>
      other is PayloadTooLong && other.length == length;

  @override
  int get hashCode => length.hashCode;

  @override
  String toString() => 'Z-Wave serial payload too long: $length';
}

/// A command frame past the 255 length ceiling.
final class CommandPayloadTooLong extends ZWaveError {
  const CommandPayloadTooLong(this.length);

  final int length;

  @override
  String get debugName => 'CommandPayloadTooLong';

  @override
  bool operator ==(Object other) =>
      other is CommandPayloadTooLong && other.length == length;

  @override
  int get hashCode => length.hashCode;

  @override
  String toString() => 'Z-Wave command-class payload too long: $length';
}

/// A checksum that failed verification.
final class ChecksumMismatch extends ZWaveError {
  const ChecksumMismatch({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ChecksumMismatch';

  @override
  bool operator ==(Object other) =>
      other is ChecksumMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'Z-Wave checksum mismatch: expected 0x${expected.toRadixString(16).padLeft(2, '0')}, got 0x${actual.toRadixString(16).padLeft(2, '0')}';
}
