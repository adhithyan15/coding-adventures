import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

/// An error encountered while parsing a WASM binary, carrying the byte
/// offset where it was detected.
class WasmParseException implements Exception {
  const WasmParseException(this.message, this.offset);

  final String message;
  final int offset;

  @override
  String toString() => 'WASM parse error at offset $offset: $message';

  @override
  bool operator ==(Object other) =>
      other is WasmParseException &&
      other.message == message &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(message, offset);
}

/// A stateless WASM module parser: raw `.wasm` bytes in, decoded
/// [WasmModule] out. No execution — pure decoding.
class WasmModuleParser {
  WasmModule parse(List<int> bytes) {
    final data = bytes is Uint8List ? bytes : Uint8List.fromList(bytes);
    return _parseModule(_Parser(data, 0, data.length), data.length);
  }
}

const _wasmMagic = [0x00, 0x61, 0x73, 0x6d];
const _wasmVersion = [0x01, 0x00, 0x00, 0x00];
const _funcTypeTag = 0x60;
const _subtypeTag = 0x50;
const _structTypeMarker = 0x5f;
const _refNullConcreteTag = 0x63;
const _refNonNullConcreteTag = 0x64;
const _endOpcode = 0x0b;

const _sectionCustom = 0;
const _sectionType = 1;
const _sectionImport = 2;
const _sectionFunction = 3;
const _sectionTable = 4;
const _sectionMemory = 5;
const _sectionGlobal = 6;
const _sectionExport = 7;
const _sectionStart = 8;
const _sectionElement = 9;
const _sectionCode = 10;
const _sectionData = 11;
const _sectionDataCount = 12;

/// Upper bound on the total locals (summed across every run-length
/// group) one function body may declare — a few dozen attacker bytes
/// must not be able to demand billions of slots.
const _maxLocals = 1000000;

/// A table entry carrying an explicit init expression starts with this
/// byte instead of a plain element type; not representable yet.
const _tableWithInitExprTag = 0x40;

/// A numbered section id's rank in the canonical required sequence.
/// `null` for Custom (allowed anywhere, any number of times) and for
/// undefined ids. DataCount (byte id 12) sorts *before* Code (10) and
/// Data (11) despite its numerically larger id.
int? _canonicalSectionOrder(int sectionId) {
  switch (sectionId) {
    case _sectionType:
      return 1;
    case _sectionImport:
      return 2;
    case _sectionFunction:
      return 3;
    case _sectionTable:
      return 4;
    case _sectionMemory:
      return 5;
    case _sectionGlobal:
      return 6;
    case _sectionExport:
      return 7;
    case _sectionStart:
      return 8;
    case _sectionElement:
      return 9;
    case _sectionDataCount:
      return 10;
    case _sectionCode:
      return 11;
    case _sectionData:
      return 12;
    default:
      return null;
  }
}

/// Internal parser cursor over a byte window with an absolute position.
/// Positions stay absolute (into the original input) across sub-parsers
/// so every error offset is directly meaningful.
class _Parser {
  _Parser(this.data, this.pos, this.end);

  final Uint8List data;
  int pos;
  final int end;

  int get remaining => end - pos;
  bool get isEmpty => pos >= end;

  WasmParseException error(String message) => WasmParseException(message, pos);

  Uint8List readBytes(int n) {
    if (remaining < n) {
      throw WasmParseException(
          'unexpected end of data: need $n bytes, only $remaining remain', pos);
    }
    final out = Uint8List.fromList(data.sublist(pos, pos + n));
    pos += n;
    return out;
  }

  int readU8() => readBytes(1)[0];

  /// Decode an unsigned LEB128 u32: bounded to 32 bits, so overlong and
  /// out-of-range encodings are rejected, never wrapped.
  int readU32leb() {
    try {
      final d = decodeUnsignedBounded(Uint8List.sublistView(data, pos, end),
          bitWidth: 32);
      pos += d.bytesRead;
      return d.value;
    } on Leb128Exception catch (e) {
      throw WasmParseException(e.message, pos + e.offset);
    }
  }

  /// Decode an unsigned LEB128 u64 (memory64/table64 limits).
  int readU64leb() {
    try {
      final d = decodeUnsignedBounded(Uint8List.sublistView(data, pos, end),
          bitWidth: 64);
      pos += d.bytesRead;
      return d.value;
    } on Leb128Exception catch (e) {
      throw WasmParseException(e.message, pos + e.offset);
    }
  }

  /// Decode a length-prefixed UTF-8 string (length counts bytes).
  String readString() {
    final len = readU32leb();
    final bytes = readBytes(len);
    try {
      return utf8.decode(bytes, allowMalformed: false);
    } on FormatException {
      throw WasmParseException('invalid UTF-8 in string', pos - len);
    }
  }

  /// Consume bytes up to and including the `end` opcode, reading each
  /// known instruction's immediate so the scan never desyncs.
  Uint8List readExpr() {
    final expr = <int>[];
    while (true) {
      final b = readU8();
      expr.add(b);
      if (b == _endOpcode) return Uint8List.fromList(expr);
      switch (b) {
        // i32.const: SIGNED, bounded to 32 bits with sign padding.
        case 0x41:
          expr.addAll(_readRawSignedLEB(32));
          break;
        // i64.const: SIGNED 64-bit.
        case 0x42:
          expr.addAll(_readRawSignedLEB(64));
          break;
        // f32.const: 4 raw bytes.
        case 0x43:
          expr.addAll(readBytes(4));
          break;
        // f64.const: 8 raw bytes.
        case 0x44:
          expr.addAll(readBytes(8));
          break;
        // global.get: an unsigned, 32-bit-bounded index.
        case 0x23:
          expr.addAll(_readRawUnsignedLEB(32));
          break;
        // ref.func: a funcidx immediate (without this the index bytes
        // would desync the scan — one ending in 0x0B misreads as `end`).
        case 0xd2:
          final start = pos;
          readU32leb();
          expr.addAll(data.sublist(start, pos));
          break;
        // ref.null: a heap-type immediate, single- or multi-byte.
        case 0xd0:
          final start = pos;
          _readValueType(this);
          expr.addAll(data.sublist(start, pos));
          break;
        default:
          // Unknown opcode inside a constant expression: keep scanning
          // for the terminator rather than failing outright.
          break;
      }
    }
  }

  Uint8List _readRawUnsignedLEB(int bitWidth) {
    final start = pos;
    try {
      final d = decodeUnsignedBounded(Uint8List.sublistView(data, pos, end),
          bitWidth: bitWidth);
      pos += d.bytesRead;
    } on Leb128Exception catch (e) {
      throw WasmParseException(e.message, pos + e.offset);
    }
    return Uint8List.fromList(data.sublist(start, pos));
  }

  Uint8List _readRawSignedLEB(int bitWidth) {
    final start = pos;
    try {
      final d = decodeSignedBounded(Uint8List.sublistView(data, pos, end),
          bitWidth: bitWidth);
      pos += d.bytesRead;
    } on Leb128Exception catch (e) {
      throw WasmParseException(e.message, pos + e.offset);
    }
    return Uint8List.fromList(data.sublist(start, pos));
  }

  /// Fork a sub-parser for exactly [len] bytes, advancing this cursor.
  _Parser subParser(int len) {
    readBytes(len);
    return _Parser(data, pos - len, pos);
  }
}

/// Decode a single value-type byte.
ValueType _decodeValueType(int byte, int offset) {
  switch (byte) {
    case 0x7f:
      return ValueType.i32;
    case 0x7e:
      return ValueType.i64;
    case 0x7d:
      return ValueType.f32;
    case 0x7c:
      return ValueType.f64;
    case 0x7b:
      return ValueType.v128;
    case 0x6e:
      return ValueType.anyref;
    case 0x6c:
      return ValueType.i31ref;
    case 0x70:
      return ValueType.funcref;
    case 0x6f:
      return ValueType.externref;
    case 0x69:
      return ValueType.exnref;
    case 0x73:
      return ValueType.nullFuncref;
    case 0x72:
      return ValueType.nullExternref;
    case 0x74:
      return ValueType.nullExnref;
    case 0x71:
      return ValueType.nullRef;
    default:
      throw WasmParseException(
          'unknown value type byte: 0x${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}',
          offset);
  }
}

/// Read one [ValueType], handling the multi-byte concrete-reference
/// encodings (`0x63`/`0x64 <typeidx>` name struct types on this path).
ValueType _readValueType(_Parser p) {
  final byte = p.readU8();
  if (byte == _refNullConcreteTag) {
    return ValueTypeStructRef(p.readU32leb());
  }
  if (byte == _refNonNullConcreteTag) {
    return ValueTypeNonNullStructRef(p.readU32leb());
  }
  return _decodeValueType(byte, p.pos - 1);
}

/// Decode a single external-kind byte (0x00–0x03; tag imports stay out
/// of this binary decoder's scope).
ExternalKind _decodeExternalKind(int byte, int offset) {
  switch (byte) {
    case 0x00:
      return ExternalKind.function;
    case 0x01:
      return ExternalKind.table;
    case 0x02:
      return ExternalKind.memory;
    case 0x03:
      return ExternalKind.global;
    default:
      throw WasmParseException(
          'unknown external kind byte: 0x${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}',
          offset);
  }
}

/// Decode a mutability byte: exactly 0x00 or 0x01, never "nonzero".
bool _decodeMutability(int byte, int offset) {
  switch (byte) {
    case 0x00:
      return false;
    case 0x01:
      return true;
    default:
      throw WasmParseException(
          'malformed mutability: 0x${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}',
          offset);
  }
}

/// Parse a `limits` entry. Returns `(limits, shared, is64)`.
(Limits, bool, bool) _parseLimits(_Parser p) {
  const is64Flag = 0x04;
  const validMask = 0x01 | 0x02 | is64Flag;
  final flagsOffset = p.pos;
  final flags = p.readU8();
  if (flags & ~validMask != 0) {
    throw WasmParseException(
        'malformed limits flags: 0x${flags.toRadixString(16).toUpperCase().padLeft(2, '0')}',
        flagsOffset);
  }
  final is64 = flags & is64Flag != 0;
  final int min;
  final int? max;
  if (is64) {
    min = p.readU64leb();
    max = flags & 0x01 != 0 ? p.readU64leb() : null;
  } else {
    min = p.readU32leb();
    max = flags & 0x01 != 0 ? p.readU32leb() : null;
  }
  return (Limits(min: min, max: max), flags & 0x02 != 0, is64);
}

void _parseTypeSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final tag = p.readU8();
    switch (tag) {
      case _funcTypeTag:
        module.types.add(_parseFuncType(p));
        break;
      case _subtypeTag:
        module.structTypes.add(_parseStructType(p));
        break;
      default:
        throw p.error('expected a function type (0x60) or struct '
            'sub-type (0x50), got 0x${tag.toRadixString(16).toUpperCase().padLeft(2, '0')}');
    }
  }
}

FuncType _parseFuncType(_Parser p) {
  final paramCount = p.readU32leb();
  final params = <ValueType>[];
  for (var i = 0; i < paramCount; i++) {
    params.add(_decodeValueType(p.readU8(), p.pos - 1));
  }
  final resultCount = p.readU32leb();
  final results = <ValueType>[];
  for (var i = 0; i < resultCount; i++) {
    results.add(_decodeValueType(p.readU8(), p.pos - 1));
  }
  return FuncType(params: params, results: results);
}

StructType _parseStructType(_Parser p) {
  final supertypeCount = p.readU32leb();
  if (supertypeCount != 0) {
    throw p.error('WasmGC struct sub-types with explicit supertypes are '
        'not supported (supertype_count = $supertypeCount)');
  }
  final marker = p.readU8();
  if (marker != _structTypeMarker) {
    throw p.error('expected struct composite-type marker 0x5F, got '
        '0x${marker.toRadixString(16).toUpperCase().padLeft(2, '0')}');
  }
  final fieldCount = p.readU32leb();
  // Never pre-allocate from the attacker-controlled count: grow on
  // demand so a truncated module errors on the first missing byte.
  final fields = <FieldType>[];
  for (var i = 0; i < fieldCount; i++) {
    final valType = _readValueType(p);
    final mutability = p.readU8();
    fields.add(
        FieldType.plain(valType, _decodeMutability(mutability, p.pos - 1)));
  }
  return StructType(fields: fields);
}

void _parseImportSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final moduleName = p.readString();
    final name = p.readString();
    final kind = _decodeExternalKind(p.readU8(), p.pos - 1);
    final ImportTypeInfo typeInfo;
    switch (kind) {
      case ExternalKind.function:
        typeInfo = ImportFunction(p.readU32leb());
        break;
      case ExternalKind.table:
        final elemType = p.readU8();
        final (limits, _, is64) = _parseLimits(p);
        typeInfo = ImportTable(
            TableType(elementType: elemType, limits: limits, is64: is64));
        break;
      case ExternalKind.memory:
        final (limits, shared, is64) = _parseLimits(p);
        typeInfo = ImportMemory(MemoryType(limits, shared: shared, is64: is64));
        break;
      case ExternalKind.global:
        final valueType = _decodeValueType(p.readU8(), p.pos - 1);
        final mutable = _decodeMutability(p.readU8(), p.pos - 1);
        typeInfo =
            ImportGlobal(GlobalType(valueType: valueType, mutable: mutable));
        break;
      // Unreachable: _decodeExternalKind never produces tag; kept so
      // a future edit adding tag decoding fails loudly here.
      // coverage:ignore-start
      case ExternalKind.tag:
        throw WasmParseException(
            'tag imports are not supported by the binary module parser', p.pos);
      // coverage:ignore-end
    }
    module.imports.add(ImportEntry(
        moduleName: moduleName, name: name, kind: kind, typeInfo: typeInfo));
  }
}

void _parseFunctionSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    module.functions.add(p.readU32leb());
  }
}

void _parseTableSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final elementTypeOffset = p.pos;
    final elementType = p.readU8();
    if (elementType == _tableWithInitExprTag) {
      throw WasmParseException(
          'table with an explicit init expression (function-references '
          'proposal) is not yet supported',
          elementTypeOffset);
    }
    final (limits, _, is64) = _parseLimits(p);
    module.tables
        .add(TableType(elementType: elementType, limits: limits, is64: is64));
  }
}

void _parseMemorySection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final (limits, shared, is64) = _parseLimits(p);
    module.memories.add(MemoryType(limits, shared: shared, is64: is64));
  }
}

void _parseGlobalSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final valueType = _decodeValueType(p.readU8(), p.pos - 1);
    final mutByte = p.readU8();
    // Validate BEFORE readExpr advances: the offset must still point
    // one-past the mutability byte itself here.
    final mutable = _decodeMutability(mutByte, p.pos - 1);
    final initExpr = p.readExpr();
    module.globals.add(GlobalEntry(
        globalType: GlobalType(valueType: valueType, mutable: mutable),
        initExpr: initExpr));
  }
}

void _parseExportSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final name = p.readString();
    final kind = _decodeExternalKind(p.readU8(), p.pos - 1);
    final index = p.readU32leb();
    module.exports.add(ExportEntry(name: name, kind: kind, index: index));
  }
}

void _parseStartSection(_Parser p, WasmModule module) {
  module.start = p.readU32leb();
}

void _parseElementSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final flags = p.readU32leb();
    final int tableIndex;
    final Uint8List offsetExpr;
    final bool isPassive;
    final bool useExprs;
    switch (flags) {
      case 0:
        tableIndex = 0;
        offsetExpr = p.readExpr();
        isPassive = false;
        useExprs = false;
        break;
      case 1:
        final elemkind = p.readU8();
        if (elemkind != 0x00) {
          throw p.error('unsupported element segment elemkind '
              '0x${elemkind.toRadixString(16).toUpperCase().padLeft(2, '0')} '
              '(only funcref/0x00 supported)');
        }
        tableIndex = 0;
        offsetExpr = Uint8List(0);
        isPassive = true;
        useExprs = false;
        break;
      case 2:
        tableIndex = p.readU32leb();
        offsetExpr = p.readExpr();
        final elemkind = p.readU8();
        if (elemkind != 0x00) {
          throw p.error('unsupported element segment elemkind '
              '0x${elemkind.toRadixString(16).toUpperCase().padLeft(2, '0')} '
              '(only funcref/0x00 supported)');
        }
        isPassive = false;
        useExprs = false;
        break;
      case 5:
        final reftype = p.readU8();
        if (reftype != 0x70) {
          throw p.error('unsupported element segment reftype '
              '0x${reftype.toRadixString(16).toUpperCase().padLeft(2, '0')} '
              '(only funcref/0x70 supported)');
        }
        tableIndex = 0;
        offsetExpr = Uint8List(0);
        isPassive = true;
        useExprs = true;
        break;
      default:
        throw p.error('unsupported element segment mode flags $flags '
            '(only 0/1/2/5 supported)');
    }
    final entryCount = p.readU32leb();
    // Grow on demand (never pre-allocate from the count): a crafted
    // u32-max count on a truncated stream must error on the first
    // missing byte, not attempt a giant allocation.
    final functionIndices = <int?>[];
    for (var j = 0; j < entryCount; j++) {
      functionIndices.add(useExprs ? _readElemExprEntry(p) : p.readU32leb());
    }
    // Every entry re-encodes as a plain ref.func/ref.null-func
    // expression (this decoder only accepts funcref-family entries),
    // keeping item_exprs populated exactly like the text parser's.
    final itemExprs = <Uint8List>[
      for (final entry in functionIndices)
        if (entry != null)
          Uint8List.fromList([0xd2, ...encodeUnsigned(entry), 0x0b])
        else
          Uint8List.fromList([0xd0, 0x70, 0x0b]),
    ];
    module.elements.add(ElementSegment(
        tableIndex: tableIndex,
        offsetExpr: offsetExpr,
        functionIndices: functionIndices,
        isPassive: isPassive,
        isDeclarative: false,
        itemExprs: itemExprs,
        declaredType: ValueType.funcref));
  }
}

/// Decode one exprs-list element entry: `ref.func funcidx` or
/// `ref.null <heaptype>` (heaptype byte consumed, value unused).
int? _readElemExprEntry(_Parser p) {
  final opcode = p.readU8();
  final int? value;
  switch (opcode) {
    case 0xd2:
      value = p.readU32leb();
      break;
    case 0xd0:
      p.readU8();
      value = null;
      break;
    default:
      throw p.error('unsupported element exprs-list entry opcode '
          '0x${opcode.toRadixString(16).toUpperCase().padLeft(2, '0')} '
          '(only ref.func/0xD2 and ref.null/0xD0 supported)');
  }
  final end = p.readU8();
  if (end != _endOpcode) {
    throw p.error('element exprs-list entry missing terminating end opcode');
  }
  return value;
}

void _parseCodeSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final bodySize = p.readU32leb();
    final body = p.subParser(bodySize);
    final localDeclCount = body.readU32leb();
    final locals = <ValueType>[];
    var totalLocals = 0;
    for (var j = 0; j < localDeclCount; j++) {
      final n = body.readU32leb();
      final vt = _decodeValueType(body.readU8(), body.pos - 1);
      totalLocals += n;
      if (totalLocals > _maxLocals) {
        throw WasmParseException(
            'too many locals: total of $totalLocals exceeds the '
            '$_maxLocals limit',
            body.pos);
      }
      for (var k = 0; k < n; k++) {
        locals.add(vt);
      }
    }
    final code = body.readBytes(body.remaining);
    if (code.isEmpty || code.last != _endOpcode) {
      throw WasmParseException(
          'END opcode expected: function body does not end with 0x0B',
          body.pos);
    }
    module.code.add(FunctionBody(locals: locals, code: code));
  }
}

void _parseDataSection(_Parser p, WasmModule module) {
  final count = p.readU32leb();
  for (var i = 0; i < count; i++) {
    final flags = p.readU32leb();
    final int memoryIndex;
    final Uint8List offsetExpr;
    final bool isPassive;
    switch (flags) {
      case 0:
        memoryIndex = 0;
        offsetExpr = p.readExpr();
        isPassive = false;
        break;
      case 1:
        memoryIndex = 0;
        offsetExpr = Uint8List(0);
        isPassive = true;
        break;
      case 2:
        memoryIndex = p.readU32leb();
        offsetExpr = p.readExpr();
        isPassive = false;
        break;
      default:
        throw p.error('unsupported data segment mode flags $flags');
    }
    final byteCount = p.readU32leb();
    final bytes = p.readBytes(byteCount);
    module.data.add(DataSegment(
        memoryIndex: memoryIndex,
        offsetExpr: offsetExpr,
        data: bytes,
        isPassive: isPassive));
  }
}

void _parseCustomSection(_Parser p, WasmModule module) {
  final name = p.readString();
  final data = p.readBytes(p.remaining);
  module.customs.add(CustomSection(name: name, data: data));
}

WasmModule _parseModule(_Parser p, int totalLength) {
  if (totalLength < 8) {
    throw WasmParseException(
        'input too short: need at least 8 bytes for the WASM header, '
        'got $totalLength',
        0);
  }
  final magic = p.readBytes(4);
  if (!_bytesEqual(magic, _wasmMagic)) {
    throw WasmParseException(
        'bad magic bytes: expected $_wasmMagic, got ${magic.toList()}', 0);
  }
  final version = p.readBytes(4);
  if (!_bytesEqual(version, _wasmVersion)) {
    throw WasmParseException(
        'unsupported WASM version: expected $_wasmVersion, '
        'got ${version.toList()}',
        4);
  }

  final module = WasmModule();
  int? dataCount;
  var lastSectionOrder = 0;
  while (!p.isEmpty) {
    final sectionIdOffset = p.pos;
    final sectionId = p.readU8();
    if (sectionId != _sectionCustom &&
        _canonicalSectionOrder(sectionId) == null) {
      throw WasmParseException(
          'malformed section id: 0x${sectionId.toRadixString(16).toUpperCase().padLeft(2, '0')}',
          sectionIdOffset);
    }
    final sectionSize = p.readU32leb();
    final sectionP = p.subParser(sectionSize);
    final order = _canonicalSectionOrder(sectionId);
    if (order != null) {
      if (order <= lastSectionOrder) {
        throw WasmParseException(
            'unexpected content after last section: section id '
            '0x${sectionId.toRadixString(16).toUpperCase().padLeft(2, '0')} '
            'is repeated or out of the required order',
            sectionIdOffset);
      }
      lastSectionOrder = order;
    }
    switch (sectionId) {
      case _sectionCustom:
        _parseCustomSection(sectionP, module);
        break;
      case _sectionType:
        _parseTypeSection(sectionP, module);
        break;
      case _sectionImport:
        _parseImportSection(sectionP, module);
        break;
      case _sectionFunction:
        _parseFunctionSection(sectionP, module);
        break;
      case _sectionTable:
        _parseTableSection(sectionP, module);
        break;
      case _sectionMemory:
        _parseMemorySection(sectionP, module);
        break;
      case _sectionGlobal:
        _parseGlobalSection(sectionP, module);
        break;
      case _sectionExport:
        _parseExportSection(sectionP, module);
        break;
      case _sectionStart:
        _parseStartSection(sectionP, module);
        break;
      case _sectionElement:
        _parseElementSection(sectionP, module);
        break;
      case _sectionCode:
        _parseCodeSection(sectionP, module);
        break;
      case _sectionData:
        _parseDataSection(sectionP, module);
        break;
      case _sectionDataCount:
        dataCount = sectionP.readU32leb();
        break;
      // Unreachable: unknown ids were rejected above. Kept as a real
      // error (not a silent skip) so a future edit recognizing a new id
      // in only one of the two places fails loudly.
      // coverage:ignore-start
      default:
        throw WasmParseException(
            'malformed section id: 0x${sectionId.toRadixString(16).toUpperCase().padLeft(2, '0')}',
            sectionIdOffset);
      // coverage:ignore-end
    }
    if (!sectionP.isEmpty) {
      throw WasmParseException(
          'section size mismatch: ${sectionP.remaining} unconsumed '
          'byte(s) left in section id '
          '0x${sectionId.toRadixString(16).toUpperCase().padLeft(2, '0')}\'s '
          'declared $sectionSize-byte payload',
          sectionP.pos);
    }
  }

  if (module.functions.length != module.code.length) {
    throw WasmParseException(
        'function and code section have inconsistent lengths: '
        '${module.functions.length} function(s), '
        '${module.code.length} code entrie(s)',
        p.pos);
  }
  if (dataCount != null && dataCount != module.data.length) {
    throw WasmParseException(
        'data count and data section have inconsistent lengths: '
        'declared $dataCount, found ${module.data.length}',
        p.pos);
  }
  module.missingDataCountSection = dataCount == null;
  return module;
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
