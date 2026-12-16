/// Versioned binary serialiser for `.ldp` profile artefacts, the
/// Dart lane of the Rust `ldp-format` crate: deterministic
/// little-endian read/write with a deduplicated string table.
///
/// Counters are [int]s: values outside 0–2^63-1 throw [RangeError]
/// (fail-loud representability policy — the source's `u64` range
/// beyond that is unrepresentable). Error `toString`s mirror the
/// source's `Display` texts byte-for-byte.
library;

import 'dart:convert';

// ---------------------------------------------------------------------------
// Constants — the on-wire encoding.
// ---------------------------------------------------------------------------

/// The 4-byte magic that opens every `.ldp` file: `LDP\0`.
const List<int> _magic = [0x4C, 0x44, 0x50, 0x00];

/// The major version this lane reads and writes.
const int _versionMajor = 1;

/// The minor version this lane writes (reads accept any minor).
const int _versionMinor = 0;

/// The fixed header language-tag field length.
const int _languageFieldLen = 16;

/// Largest string-table count / record count (the `u32` field range).
const int _maxU32 = 0xFFFFFFFF;

/// Largest counter value (the 63-bit signed `int` range).
const int _maxCounter = 0x7FFFFFFFFFFFFFFF;

// ---------------------------------------------------------------------------
// Public types.
// ---------------------------------------------------------------------------

/// A complete `.ldp` artefact in memory.
class LdpFile {
  const LdpFile({required this.header, required this.modules});

  /// File-level header.
  final Header header;

  /// One record per IIR module that contributed observations.
  final List<ModuleRecord> modules;

  @override
  bool operator ==(Object other) =>
      other is LdpFile &&
      other.header == header &&
      _listsEqual(other.modules, modules);

  @override
  int get hashCode => Object.hash(header, Object.hashAll(modules));

  @override
  String toString() => 'LdpFile($header, ${modules.length} modules)';
}

/// Header — the fixed first 32 bytes of every `.ldp` file.
class Header {
  const Header(
      {required this.version, required this.language, required this.flags});

  /// `(major, minor)` version pair. Reads accept any minor and
  /// require major 1; writes always emit (1, 0) (mirroring the
  /// source, which ignores the field on write).
  final (int, int) version;

  /// Lower-snake-case ASCII language tag. Decoded from the 16-byte
  /// raw field by cutting at the first NUL.
  final String language;

  /// Header flags (bit 0 = closed-world, bit 1 = JIT-source).
  final int flags;

  @override
  bool operator ==(Object other) =>
      other is Header &&
      other.version == version &&
      other.language == language &&
      other.flags == flags;

  @override
  int get hashCode => Object.hash(version, language, flags);

  @override
  String toString() => 'Header(${version.$1}.${version.$2}, $language)';
}

/// Per-module record — one module that contributed observations.
class ModuleRecord {
  const ModuleRecord({required this.name, required this.functions});

  /// Name of the IIRModule.
  final String name;

  /// Functions in this module that have profile data.
  final List<FunctionRecord> functions;

  @override
  bool operator ==(Object other) =>
      other is ModuleRecord &&
      other.name == name &&
      _listsEqual(other.functions, functions);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(functions));

  @override
  String toString() => 'ModuleRecord($name, ${functions.length} functions)';
}

/// Per-function record — call counts + per-instruction observations.
class FunctionRecord {
  const FunctionRecord({
    required this.name,
    required this.params,
    required this.callCount,
    required this.totalSelfTimeNs,
    required this.typeStatus,
    required this.promotionState,
    required this.instructions,
  });

  /// Function name.
  final String name;

  /// Declared types of each parameter, in order.
  final List<String> params;

  /// Number of times the dispatcher entered this function.
  final int callCount;

  /// Total self time across all activations, in nanoseconds.
  final int totalSelfTimeNs;

  /// Type-status snapshot at the moment the artefact was written.
  final TypeStatus typeStatus;

  /// Promotion-state snapshot.
  final PromotionState promotionState;

  /// Per-instruction observations (sparse).
  final List<InstructionRecord> instructions;

  @override
  bool operator ==(Object other) =>
      other is FunctionRecord &&
      other.name == name &&
      _listsEqual(other.params, params) &&
      other.callCount == callCount &&
      other.totalSelfTimeNs == totalSelfTimeNs &&
      other.typeStatus == typeStatus &&
      other.promotionState == promotionState &&
      _listsEqual(other.instructions, instructions);

  @override
  int get hashCode => Object.hash(
        name,
        Object.hashAll(params),
        callCount,
        totalSelfTimeNs,
        typeStatus,
        promotionState,
        Object.hashAll(instructions),
      );

  @override
  String toString() => 'FunctionRecord($name, ${params.length} params, '
      '${instructions.length} instructions)';
}

/// Per-instruction record — one entry per instruction that produced
/// observations during the profiled run.
class InstructionRecord {
  const InstructionRecord({
    required this.instrIndex,
    required this.opcode,
    required this.observationCount,
    required this.observedKind,
    required this.observationCountAtPromotion,
    required this.timeToFirstObservationNs,
    required this.timeToPromotionNs,
    required this.typesSeen,
  });

  /// Index of the instruction within the function.
  final int instrIndex;

  /// Opcode mnemonic.
  final String opcode;

  /// Total observations recorded for this instruction.
  final int observationCount;

  /// Final V8-style state machine kind.
  final ObservedKind observedKind;

  /// `observationCount` at promotion time (`0` if never promoted).
  final int observationCountAtPromotion;

  /// Time from function entry to the first observation, in ns.
  final int timeToFirstObservationNs;

  /// Time from function entry to JIT promotion, in ns.
  final int timeToPromotionNs;

  /// Each unique type observed at this site, with its count.
  final List<(String, int)> typesSeen;

  @override
  bool operator ==(Object other) =>
      other is InstructionRecord &&
      other.instrIndex == instrIndex &&
      other.opcode == opcode &&
      other.observationCount == observationCount &&
      other.observedKind == observedKind &&
      other.observationCountAtPromotion == observationCountAtPromotion &&
      other.timeToFirstObservationNs == timeToFirstObservationNs &&
      other.timeToPromotionNs == timeToPromotionNs &&
      _pairsEqual(other.typesSeen, typesSeen);

  @override
  int get hashCode => Object.hash(
        instrIndex,
        opcode,
        observationCount,
        observedKind,
        observationCountAtPromotion,
        timeToFirstObservationNs,
        timeToPromotionNs,
        Object.hashAll(typesSeen),
      );

  @override
  String toString() => 'InstructionRecord($instrIndex $opcode $observedKind)';
}

/// Function-level type-status snapshot at write time.
enum TypeStatus {
  /// Every instruction had a concrete `type_hint`.
  fullyTyped,

  /// Some typed, some `"any"`.
  partiallyTyped,

  /// All `"any"` — no static type information.
  untyped;

  /// The on-wire byte (0/1/2).
  int get asU8 => switch (this) {
        TypeStatus.fullyTyped => 0,
        TypeStatus.partiallyTyped => 1,
        TypeStatus.untyped => 2,
      };

  /// Decode an on-wire byte, throwing [BadTypeStatus] outside 0..=2.
  static TypeStatus fromU8(int value) => switch (value) {
        0 => TypeStatus.fullyTyped,
        1 => TypeStatus.partiallyTyped,
        2 => TypeStatus.untyped,
        _ => throw BadTypeStatus(value),
      };
}

/// Function-level JIT promotion state at write time.
enum PromotionState {
  /// Function ran in the interpreter only.
  interp,

  /// Function got JIT-compiled.
  jiTted,

  /// Function was JIT-compiled then deoptimised back.
  deopted;

  /// The on-wire byte (0/1/2).
  int get asU8 => switch (this) {
        PromotionState.interp => 0,
        PromotionState.jiTted => 1,
        PromotionState.deopted => 2,
      };

  /// Decode an on-wire byte, throwing [BadPromotionState] outside 0..=2.
  static PromotionState fromU8(int value) => switch (value) {
        0 => PromotionState.interp,
        1 => PromotionState.jiTted,
        2 => PromotionState.deopted,
        _ => throw BadPromotionState(value),
      };
}

/// Final V8-style IC state machine on a single instruction.
enum ObservedKind {
  /// Slot was allocated but never observed.
  uninit,

  /// One distinct type observed.
  mono,

  /// 2-4 distinct types.
  poly,

  /// 5+ distinct types.
  mega;

  /// The on-wire byte (0/1/2/3).
  int get asU8 => switch (this) {
        ObservedKind.uninit => 0,
        ObservedKind.mono => 1,
        ObservedKind.poly => 2,
        ObservedKind.mega => 3,
      };

  /// Decode an on-wire byte, throwing [BadObservedKind] outside 0..=3.
  static ObservedKind fromU8(int value) => switch (value) {
        0 => ObservedKind.uninit,
        1 => ObservedKind.mono,
        2 => ObservedKind.poly,
        3 => ObservedKind.mega,
        _ => throw BadObservedKind(value),
      };
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _pairsEqual(List<(String, int)> a, List<(String, int)> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ---------------------------------------------------------------------------
// Error types. `toString` mirrors the source's `Display` text
// byte-for-byte; equality is exact (the source derives neither
// `PartialEq` — the lane adds it so tests pin failures precisely).
// ---------------------------------------------------------------------------

/// Errors [readLdp] surfaces. Never anything else on malformed input
/// (plus [RangeError] for non-`u8` input bytes, checked first).
sealed class LdpReadError {
  const LdpReadError();
}

/// I/O error reading the underlying source. Unreachable in Dart
/// (reads are over in-memory bytes); kept for vocabulary parity.
final class ReadIo extends LdpReadError {
  const ReadIo(this.message);

  /// The underlying I/O failure description.
  final String message;

  @override
  bool operator ==(Object other) => other is ReadIo && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'I/O error: $message';
}

/// First 4 bytes don't match `LDP\0`.
final class BadMagic extends LdpReadError {
  const BadMagic(this.got);

  /// The 4 bytes actually found.
  final List<int> got;

  @override
  bool operator ==(Object other) =>
      other is BadMagic && _listsEqual(other.got, got);

  @override
  int get hashCode => Object.hashAll(got);

  // Rust `{:?}` on `[u8; 4]` prints `[66, 65, 68, 0]`.
  @override
  String toString() => 'bad magic: got [${got.join(', ')}], expected b"LDP\\0"';
}

/// Major version doesn't match the version this lane ships.
final class UnsupportedMajorVersion extends LdpReadError {
  const UnsupportedMajorVersion({required this.got, required this.expected});

  /// The major version found.
  final int got;

  /// The major version this lane handles.
  final int expected;

  @override
  bool operator ==(Object other) =>
      other is UnsupportedMajorVersion &&
      other.got == got &&
      other.expected == expected;

  @override
  int get hashCode => Object.hash(got, expected);

  @override
  String toString() =>
      'unsupported major version: got $got, this crate handles $expected';
}

/// Multi-byte field truncated mid-record.
final class UnexpectedEof extends LdpReadError {
  const UnexpectedEof(this.context);

  /// Which field was being read (source context strings verbatim).
  final String context;

  @override
  bool operator ==(Object other) =>
      other is UnexpectedEof && other.context == context;

  @override
  int get hashCode => context.hashCode;

  @override
  String toString() => 'unexpected EOF in $context';
}

/// String-table index out of range.
final class BadStringIndex extends LdpReadError {
  const BadStringIndex({required this.idx, required this.tableLen});

  /// The offending index.
  final int idx;

  /// The table length.
  final int tableLen;

  @override
  bool operator ==(Object other) =>
      other is BadStringIndex && other.idx == idx && other.tableLen == tableLen;

  @override
  int get hashCode => Object.hash(idx, tableLen);

  @override
  String toString() => 'string index $idx out of range (table_len=$tableLen)';
}

/// `language` field bytes after NUL-trimming aren't valid UTF-8.
final class LanguageNotUtf8 extends LdpReadError {
  const LanguageNotUtf8();

  @override
  bool operator ==(Object other) => other is LanguageNotUtf8;

  @override
  int get hashCode => 0x1a2b3c;

  @override
  String toString() => 'language field is not valid UTF-8';
}

/// String-table entry with invalid UTF-8 bytes. (The source's
/// quirk: `from_utf8` failure maps onto this variant; genuine
/// truncation surfaces as `UnexpectedEof("string bytes")` first.)
final class ReadStringTooLong extends LdpReadError {
  const ReadStringTooLong(this.len);

  /// The entry's declared byte length.
  final int len;

  @override
  bool operator ==(Object other) =>
      other is ReadStringTooLong && other.len == len;

  @override
  int get hashCode => len.hashCode;

  @override
  String toString() => 'string-table entry length $len too large';
}

/// `observed_kind` byte not in 0..=3.
final class BadObservedKind extends LdpReadError {
  const BadObservedKind(this.got);

  /// The offending byte.
  final int got;

  @override
  bool operator ==(Object other) =>
      other is BadObservedKind && other.got == got;

  @override
  int get hashCode => got.hashCode;

  @override
  String toString() => 'bad observed_kind byte: $got';
}

/// `type_status_at_record` byte not in 0..=2.
final class BadTypeStatus extends LdpReadError {
  const BadTypeStatus(this.got);

  /// The offending byte.
  final int got;

  @override
  bool operator ==(Object other) => other is BadTypeStatus && other.got == got;

  @override
  int get hashCode => got.hashCode;

  @override
  String toString() => 'bad type_status byte: $got';
}

/// `promotion_state` byte not in 0..=2.
final class BadPromotionState extends LdpReadError {
  const BadPromotionState(this.got);

  /// The offending byte.
  final int got;

  @override
  bool operator ==(Object other) =>
      other is BadPromotionState && other.got == got;

  @override
  int get hashCode => got.hashCode;

  @override
  String toString() => 'bad promotion_state byte: $got';
}

/// Errors [writeLdp] surfaces.
sealed class LdpWriteError {
  const LdpWriteError();
}

/// I/O error writing to the underlying sink. Unreachable in Dart
/// (writes go to a growable buffer); kept for vocabulary parity.
final class WriteIo extends LdpWriteError {
  const WriteIo(this.message);

  /// The underlying I/O failure description.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is WriteIo && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'I/O error: $message';
}

/// `language` longer than 16 bytes (the fixed header field).
final class LanguageTooLong extends LdpWriteError {
  const LanguageTooLong(this.len);

  /// The tag's byte length.
  final int len;

  @override
  bool operator ==(Object other) =>
      other is LanguageTooLong && other.len == len;

  @override
  int get hashCode => len.hashCode;

  @override
  String toString() => 'language tag is $len bytes; max 16';
}

/// `language` contains non-ASCII bytes.
final class LanguageNotAscii extends LdpWriteError {
  const LanguageNotAscii();

  @override
  bool operator ==(Object other) => other is LanguageNotAscii;

  @override
  int get hashCode => 0x4d5e6f;

  @override
  String toString() => 'language tag contains non-ASCII bytes';
}

/// A count grew beyond `u32::MAX` — raised for the string table and,
/// mirroring the source, for module/function/instruction/type counts.
final class StringTableOverflow extends LdpWriteError {
  const StringTableOverflow();

  @override
  bool operator ==(Object other) => other is StringTableOverflow;

  @override
  int get hashCode => 0x707172;

  @override
  String toString() => 'string table exceeds u32::MAX entries';
}

/// A single string is longer than `u16::MAX` bytes.
final class WriteStringTooLong extends LdpWriteError {
  const WriteStringTooLong(this.len);

  /// The string's byte length.
  final int len;

  @override
  bool operator ==(Object other) =>
      other is WriteStringTooLong && other.len == len;

  @override
  int get hashCode => len.hashCode;

  @override
  String toString() => 'individual string is $len bytes; max u16::MAX';
}

// ---------------------------------------------------------------------------
// Read
// ---------------------------------------------------------------------------

/// Read an `.ldp` file from [bytes].
///
/// Returns the parsed [LdpFile] or throws a typed [LdpReadError].
/// Never throws anything else on malformed input (input bytes
/// outside 0–255 throw [RangeError], checked first). Trailing bytes
/// past the last record are ignored, mirroring the source.
LdpFile readLdp(List<int> bytes) {
  _checkBytes(bytes);
  final r = _Reader(bytes);

  // ── Header ──
  final magic = r.readSlice(4, 'magic');
  if (!_listsEqual(magic, _magic)) {
    throw BadMagic(magic);
  }
  final versionMajor = r.readU16('version_major');
  final versionMinor = r.readU16('version_minor');
  if (versionMajor != _versionMajor) {
    throw UnsupportedMajorVersion(got: versionMajor, expected: _versionMajor);
  }
  final langBytes = r.readSlice(_languageFieldLen, 'language');
  final language = _decodeLanguage(langBytes);
  final flags = r.readU32('flags');
  final recordCount = r.readU32('record_count');
  r.readU32('reserved');

  // ── String table ──
  final strCount = r.readU32('str_count');
  final strings = <String>[];
  for (var i = 0; i < strCount; i++) {
    final len = r.readU16('string length');
    final buf = r.readSlice(len, 'string bytes');
    r.readU8('string NUL terminator'); // read but never validated
    strings.add(_decodeTableString(buf, len));
  }

  String lookup(int idx) {
    if (idx < 0 || idx >= strings.length) {
      throw BadStringIndex(idx: idx, tableLen: strings.length);
    }
    return strings[idx];
  }

  // ── Module records ──
  final modules = <ModuleRecord>[];
  for (var m = 0; m < recordCount; m++) {
    final moduleNameIdx = r.readU32('module_name_idx');
    final functionCount = r.readU32('function_count');
    final functions = <FunctionRecord>[];
    for (var f = 0; f < functionCount; f++) {
      final functionNameIdx = r.readU32('function_name_idx');
      final paramCount = r.readU8('param_count');
      r.readSlice(3, 'function _pad');
      final params = <String>[];
      for (var p = 0; p < paramCount; p++) {
        params.add(lookup(r.readU32('param type_idx')));
      }
      final callCount = r.readU64('call_count');
      final totalSelfTimeNs = r.readU64('total_self_time_ns');
      final tsByte = r.readU8('type_status');
      final psByte = r.readU8('promotion_state');
      r.readSlice(2, 'function _pad2');
      final instrCount = r.readU32('instr_count');
      final instructions = <InstructionRecord>[];
      for (var i = 0; i < instrCount; i++) {
        final instrIndex = r.readU32('instr_index');
        final opcodeIdx = r.readU32('opcode_idx');
        final observationCount = r.readU32('observation_count');
        final kindByte = r.readU8('observed_kind');
        r.readSlice(3, 'instr _pad');
        final observationCountAtPromotion =
            r.readU32('observation_count_at_promotion');
        final timeToFirstObservationNs =
            r.readU64('time_to_first_observation_ns');
        final timeToPromotionNs = r.readU64('time_to_promotion_ns');
        final typesSeenCount = r.readU32('types_seen_count');
        final typesSeen = <(String, int)>[];
        for (var t = 0; t < typesSeenCount; t++) {
          final typeIdx = r.readU32('type_idx');
          final typeCount = r.readU32('type_count');
          typesSeen.add((lookup(typeIdx), typeCount));
        }
        r.readU32('ic_entry_count'); // reserved in v1: read, dropped
        // Resolution order mirrors the source exactly: the opcode
        // lookup precedes the kind decode, and both happen here —
        // after the types loop — so a bad opcode index beats a bad
        // kind byte.
        instructions.add(InstructionRecord(
          instrIndex: instrIndex,
          opcode: lookup(opcodeIdx),
          observationCount: observationCount,
          observedKind: ObservedKind.fromU8(kindByte),
          observationCountAtPromotion: observationCountAtPromotion,
          timeToFirstObservationNs: timeToFirstObservationNs,
          timeToPromotionNs: timeToPromotionNs,
          typesSeen: typesSeen,
        ));
      }
      functions.add(FunctionRecord(
        name: lookup(functionNameIdx),
        params: params,
        callCount: callCount,
        totalSelfTimeNs: totalSelfTimeNs,
        typeStatus: TypeStatus.fromU8(tsByte),
        promotionState: PromotionState.fromU8(psByte),
        instructions: instructions,
      ));
    }
    modules.add(ModuleRecord(
      name: lookup(moduleNameIdx),
      functions: functions,
    ));
  }

  return LdpFile(
    header: Header(
      version: (versionMajor, versionMinor),
      language: language,
      flags: flags,
    ),
    modules: modules,
  );
}

/// Cut the language field at the FIRST NUL (not trailing NULs) and
/// UTF-8 decode the head, mirroring `decode_language` exactly.
String _decodeLanguage(List<int> bytes) {
  final end = bytes.indexOf(0);
  final head = end < 0 ? bytes : bytes.sublist(0, end);
  try {
    return utf8.decode(head);
  } on FormatException {
    throw const LanguageNotUtf8();
  }
}

/// Decode a string-table entry, mapping invalid UTF-8 onto
/// [ReadStringTooLong] (the source's quirk).
String _decodeTableString(List<int> bytes, int len) {
  try {
    return utf8.decode(bytes);
  } on FormatException {
    throw ReadStringTooLong(len);
  }
}

// ---------------------------------------------------------------------------
// Write
// ---------------------------------------------------------------------------

/// Write an `.ldp` file to a fresh byte buffer.
///
/// Output is deterministic: byte-identical input produces
/// byte-identical output. The string table is built in
/// first-occurrence order during the write.
List<int> writeLdp(LdpFile file) {
  // ── Build string table in first-occurrence order ──
  final strings = <String>[];
  final strIdx = <String, int>{};
  int intern(String s) {
    final hit = strIdx[s];
    if (hit != null) return hit;
    if (strings.length > _maxU32) {
      throw const StringTableOverflow();
    }
    final byteLen = utf8.encode(s).length;
    if (byteLen > 0xFFFF) {
      throw WriteStringTooLong(byteLen);
    }
    final i = strings.length;
    strings.add(s);
    strIdx[s] = i;
    return i;
  }

  // Pre-walk every module to populate the table; the walk order
  // matches the eventual write order, which is what makes the
  // layout deterministic.
  final moduleIdxs = <_ModuleIdx>[];
  for (final module in file.modules) {
    final moduleNameIdx = intern(module.name);
    final functionIdxs = <_FunctionIdx>[];
    for (final function in module.functions) {
      final functionNameIdx = intern(function.name);
      final paramIdxs = <int>[];
      for (final p in function.params) {
        paramIdxs.add(intern(p));
      }
      final instrIdxs = <_InstrIdx>[];
      for (final instr in function.instructions) {
        final opcodeIdx = intern(instr.opcode);
        final typesIdxs = <(int, int)>[];
        for (final (ty, count) in instr.typesSeen) {
          _checkU32(count, 'type count');
          typesIdxs.add((intern(ty), count));
        }
        instrIdxs.add(_InstrIdx(opcodeIdx, typesIdxs));
      }
      functionIdxs.add(_FunctionIdx(functionNameIdx, paramIdxs, instrIdxs));
    }
    moduleIdxs.add(_ModuleIdx(moduleNameIdx, functionIdxs));
  }

  // ── Now do the actual write in one sequential pass ──
  final w = _Writer();

  // Header. NOTE: the version written is always the (1, 0)
  // constants — the file's own header version is ignored,
  // mirroring the source.
  w.writeBytes(_magic);
  w.writeU16(_versionMajor);
  w.writeU16(_versionMinor);
  w.writeBytes(_encodeLanguage(file.header.language));
  _checkU32(file.header.flags, 'flags');
  w.writeU32(file.header.flags);
  w.writeU32(_checkedCount(file.modules.length));
  w.writeU32(0); // reserved

  // String table.
  w.writeU32(_checkedCount(strings.length));
  for (final s in strings) {
    final bytes = utf8.encode(s);
    // Length already validated in `intern`.
    w.writeU16(bytes.length);
    w.writeBytes(bytes);
    w.writeU8(0); // NUL terminator
  }

  // Module records (pre-computed indices; same walk order).
  for (var mi = 0; mi < moduleIdxs.length; mi++) {
    final module = file.modules[mi];
    final midx = moduleIdxs[mi];
    w.writeU32(midx.name);
    w.writeU32(_checkedCount(module.functions.length));
    for (var fi = 0; fi < midx.functions.length; fi++) {
      final function = module.functions[fi];
      final fidx = midx.functions[fi];
      w.writeU32(fidx.name);
      // QUIRK (mirrored): the count byte saturates at 255 while ALL
      // params are still written, so >255 params misalign the read.
      w.writeU8(fidx.params.length > 0xFF ? 0xFF : fidx.params.length);
      w.writeBytes(const [0, 0, 0]);
      for (final p in fidx.params) {
        w.writeU32(p);
      }
      _checkCounter(function.callCount, 'call_count');
      _checkCounter(function.totalSelfTimeNs, 'total_self_time_ns');
      w.writeU64(function.callCount);
      w.writeU64(function.totalSelfTimeNs);
      w.writeU8(function.typeStatus.asU8);
      w.writeU8(function.promotionState.asU8);
      w.writeBytes(const [0, 0]);
      w.writeU32(_checkedCount(function.instructions.length));
      for (var ii = 0; ii < fidx.instructions.length; ii++) {
        final instr = function.instructions[ii];
        final iidx = fidx.instructions[ii];
        _checkU32(instr.instrIndex, 'instr_index');
        _checkU32(instr.observationCount, 'observation_count');
        _checkU32(instr.observationCountAtPromotion,
            'observation_count_at_promotion');
        _checkCounter(
            instr.timeToFirstObservationNs, 'time_to_first_observation_ns');
        _checkCounter(instr.timeToPromotionNs, 'time_to_promotion_ns');
        w.writeU32(instr.instrIndex);
        w.writeU32(iidx.opcode);
        w.writeU32(instr.observationCount);
        w.writeU8(instr.observedKind.asU8);
        w.writeBytes(const [0, 0, 0]);
        w.writeU32(instr.observationCountAtPromotion);
        w.writeU64(instr.timeToFirstObservationNs);
        w.writeU64(instr.timeToPromotionNs);
        w.writeU32(_checkedCount(iidx.typesSeen.length));
        for (final (tyIdx, count) in iidx.typesSeen) {
          w.writeU32(tyIdx);
          w.writeU32(count);
        }
        w.writeU32(0); // ic_entry_count, reserved in v1
      }
    }
  }

  return w.bytes;
}

/// Pre-computed string-table indices for one module (mirrors the
/// source's private `ModuleIdx`).
class _ModuleIdx {
  const _ModuleIdx(this.name, this.functions);

  final int name;
  final List<_FunctionIdx> functions;
}

/// Pre-computed string-table indices for one function.
class _FunctionIdx {
  const _FunctionIdx(this.name, this.params, this.instructions);

  final int name;
  final List<int> params;
  final List<_InstrIdx> instructions;
}

/// Pre-computed string-table indices for one instruction.
class _InstrIdx {
  const _InstrIdx(this.opcode, this.typesSeen);

  final int opcode;
  final List<(int, int)> typesSeen;
}

/// A record/element count as a `u32`, with the source's overflow
/// mapping (counts share the string-table overflow variant).
int _checkedCount(int n) {
  if (n > _maxU32) throw const StringTableOverflow();
  return n;
}

/// Encode the language tag into the fixed 16-byte header field.
List<int> _encodeLanguage(String language) {
  final bytes = utf8.encode(language);
  if (bytes.length > _languageFieldLen) {
    throw LanguageTooLong(bytes.length);
  }
  if (!bytes.every((b) => b < 128)) {
    throw const LanguageNotAscii();
  }
  return [...bytes, ...List.filled(_languageFieldLen - bytes.length, 0)];
}

/// Throw a [RangeError] unless [v] is a `u32`.
void _checkU32(int v, String field) {
  if (v < 0 || v > _maxU32) {
    throw RangeError('$field $v outside the u32 range');
  }
}

/// Throw a [RangeError] unless [v] fits the 63-bit counter range.
void _checkCounter(int v, String field) {
  if (v < 0 || v > _maxCounter) {
    throw RangeError('$field $v outside the counter range');
  }
}

/// Throw a [RangeError] unless every byte is a `u8`.
void _checkBytes(List<int> bytes) {
  for (final b in bytes) {
    if (b < 0 || b > 255) {
      throw RangeError('byte $b outside the u8 range');
    }
  }
}

// ---------------------------------------------------------------------------
// Byte reader / writer — small wrappers that surface typed errors.
// ---------------------------------------------------------------------------

/// Cursor over the input bytes; short reads throw [UnexpectedEof]
/// with the source's context strings verbatim.
class _Reader {
  _Reader(this._input) : _offset = 0;

  final List<int> _input;
  int _offset;

  List<int> readSlice(int len, String context) {
    if (_offset + len > _input.length) {
      throw UnexpectedEof(context);
    }
    final slice = _input.sublist(_offset, _offset + len);
    _offset += len;
    return slice;
  }

  int readU8(String context) => readSlice(1, context)[0];

  int readU16(String context) {
    final b = readSlice(2, context);
    return b[0] | (b[1] << 8);
  }

  int readU32(String context) {
    final b = readSlice(4, context);
    return b[0] | (b[1] << 8) | (b[2] << 16) | (b[3] << 24);
  }

  int readU64(String context) {
    final b = readSlice(8, context);
    // Fail loud before composing: bytes at/above 2^63 are
    // unrepresentable as an `int` counter.
    if (b[7] >= 0x80) {
      throw RangeError('u64 field $context exceeds the counter range');
    }
    var v = 0;
    for (var i = 7; i >= 0; i--) {
      v = v * 256 + b[i];
    }
    return v;
  }
}

/// Growable little-endian byte sink.
class _Writer {
  final List<int> bytes = <int>[];

  void writeBytes(List<int> chunk) => bytes.addAll(chunk);

  void writeU8(int v) => bytes.add(v);

  void writeU16(int v) {
    bytes.add(v & 0xFF);
    bytes.add((v >> 8) & 0xFF);
  }

  void writeU32(int v) {
    bytes.add(v & 0xFF);
    bytes.add((v >> 8) & 0xFF);
    bytes.add((v >> 16) & 0xFF);
    bytes.add((v >> 24) & 0xFF);
  }

  void writeU64(int v) {
    for (var i = 0; i < 8; i++) {
      bytes.add((v >> (8 * i)) & 0xFF);
    }
  }
}
