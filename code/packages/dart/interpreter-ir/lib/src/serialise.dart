/// Binary serialisation for [IIRModule].
///
/// The Dart lane of the reference `serialise` module. See the
/// reference docs for the wire format (versions 1.0–1.3).
library;

import 'dart:convert';
import 'dart:typed_data';

import 'function.dart';
import 'instr.dart';
import 'module.dart';
import 'module_exports.dart';

const List<int> _magic = [0x49, 0x49, 0x52, 0x00];
const int _versionMajor = 1;
const int _versionMinor = 1;
const int _versionMinorStrCeiling = 2;
const int _versionMinorBytes = 3;
const int _kindBytes = 5;
const int _tagExports = 0x10;
const int _tagImports = 0x11;
const int _tagStrCeiling = 0x12;

// ---------------------------------------------------------------------------
// Writer helpers
// ---------------------------------------------------------------------------

void _writeU8(BytesBuilder buf, int v) {
  buf.addByte(v);
}

void _writeU32Le(BytesBuilder buf, int v) {
  final b = ByteData(4)..setUint32(0, v, Endian.little);
  buf.add(b.buffer.asUint8List());
}

void _writeI64Le(BytesBuilder buf, int v) {
  final b = ByteData(8)..setInt64(0, v, Endian.little);
  buf.add(b.buffer.asUint8List());
}

void _writeF64Le(BytesBuilder buf, double v) {
  final b = ByteData(8)..setFloat64(0, v, Endian.little);
  buf.add(b.buffer.asUint8List());
}

void _writeStr(BytesBuilder buf, String s) {
  _writeBytes(buf, utf8.encode(s));
}

/// A `u32` length prefix and the bytes.
void _writeBytes(BytesBuilder buf, List<int> encoded) {
  // Untestable: a 4 GiB field cannot be built in a test (the
  // reference's expect!() is equally untriggerable).
  // coverage:ignore-start
  if (encoded.length > 0xFFFFFFFF) {
    throw StateError('IIR string field exceeds 4 GiB — cannot serialise');
  }
  // coverage:ignore-end
  _writeU32Le(buf, encoded.length);
  buf.add(encoded);
}

void _writeCount(BytesBuilder buf, int n, String subject) {
  if (n > 0xFFFFFFFF) {
    throw StateError('$subject exceeds u32::MAX — cannot serialise');
  }
  // Negative counts are unrepresentable in the reference's unsigned
  // types; fail closed rather than wrapping or throwing RangeError.
  if (n < 0) {
    throw StateError('$subject is negative ($n) — cannot serialise');
  }
  _writeU32Le(buf, n);
}

/// Guard a raw u32 field (no reference text exists — the reference's
/// unsigned types make out-of-range values unrepresentable).
void _checkU32(int v, String what) {
  if (v < 0 || v > 0xFFFFFFFF) {
    throw StateError('$what out of u32 range: $v — cannot serialise');
  }
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Serialise an [IIRModule] to a compact binary representation.
List<int> serialise(IIRModule module) {
  final buf = BytesBuilder();
  buf.add(_magic);
  _writeU8(buf, _versionMajor);
  // The oldest version that can say what the module says.
  final hasBytes = module.functions
      .expand((f) => f.instructions)
      .expand((i) => i.srcs)
      .any((op) => op is OpBytes);
  final int minor;
  if (hasBytes) {
    minor = _versionMinorBytes;
  } else if (module.strMaxBytes != null) {
    minor = _versionMinorStrCeiling;
  } else {
    minor = _versionMinor;
  }
  _writeU8(buf, minor);
  _writeCount(buf, module.functions.length, 'function count');
  _writeStr(buf, module.name);
  _writeStr(buf, module.language);
  _writeStr(buf, module.entryPoint ?? '');

  for (final fn in module.functions) {
    _serialiseFunction(buf, fn);
  }

  _writeU8(buf, _tagExports);
  _writeCount(buf, module.exports.length, 'exports count');
  for (final export in module.exports) {
    _serialiseExport(buf, export);
  }

  _writeU8(buf, _tagImports);
  _writeCount(buf, module.imports.length, 'imports count');
  for (final imp in module.imports) {
    _serialiseImport(buf, imp);
  }

  // The raw field, not strCeiling(): a malformed value round-trips.
  if (minor == _versionMinorBytes) {
    _writeU8(buf, _tagStrCeiling);
    _writeU8(buf, module.strMaxBytes != null ? 1 : 0);
    final max = module.strMaxBytes;
    if (max != null) {
      _checkU32(max, 'str_max_bytes');
      _writeU32Le(buf, max);
    }
  } else {
    final max = module.strMaxBytes;
    if (max != null) {
      _writeU8(buf, _tagStrCeiling);
      _checkU32(max, 'str_max_bytes');
      _writeU32Le(buf, max);
    }
  }

  return buf.toBytes();
}

void _serialiseExport(BytesBuilder buf, IIRExport export) {
  _writeStr(buf, export.functionName);
  _writeStr(buf, export.alias ?? '');
}

void _serialiseImport(BytesBuilder buf, IIRImport import) {
  _writeStr(buf, import.moduleName);
  _writeStr(buf, import.functionName);
  _writeStr(buf, import.localAlias ?? '');
  _writeCount(buf, import.paramTypes.length, 'param_types count');
  for (final pt in import.paramTypes) {
    _writeStr(buf, pt);
  }
  _writeStr(buf, import.returnType);
}

void _serialiseFunction(BytesBuilder buf, IIRFunction fn) {
  _writeStr(buf, fn.name);
  _writeStr(buf, fn.returnType);
  _writeCount(buf, fn.params.length, 'param count');
  for (final (paramName, paramType) in fn.params) {
    _writeStr(buf, paramName);
    _writeStr(buf, paramType);
  }
  _writeCount(buf, fn.instructions.length, 'instruction count');
  _writeCount(buf, fn.registerCount, 'register_count');
  _writeU8(buf, _typeStatusToByte(fn.typeStatus));
  for (final instr in fn.instructions) {
    _serialiseInstr(buf, instr);
  }
}

void _serialiseInstr(BytesBuilder buf, IIRInstr instr) {
  _writeStr(buf, instr.op);
  final dest = instr.dest;
  if (dest != null) {
    _writeU8(buf, 1);
    _writeStr(buf, dest);
  } else {
    _writeU8(buf, 0);
  }
  _writeStr(buf, instr.typeHint);
  _writeCount(buf, instr.srcs.length, 'src count');
  for (final src in instr.srcs) {
    if (src is OpVar) {
      _writeU8(buf, 0);
      _writeStr(buf, src.name);
    } else if (src is OpInt) {
      _writeU8(buf, 1);
      _writeI64Le(buf, src.value);
    } else if (src is OpFloat) {
      _writeU8(buf, 2);
      _writeF64Le(buf, src.value);
    } else if (src is OpBool) {
      _writeU8(buf, 3);
      _writeU8(buf, src.value ? 1 : 0);
    } else if (src is OpStr) {
      _writeU8(buf, 4);
      _writeStr(buf, src.value);
    } else if (src is OpBytes) {
      _writeU8(buf, _kindBytes);
      _writeBytes(buf, src.bytes);
    }
  }
}

int _typeStatusToByte(FunctionTypeStatus status) {
  switch (status) {
    case FunctionTypeStatus.Untyped:
      return 0;
    case FunctionTypeStatus.PartiallyTyped:
      return 1;
    case FunctionTypeStatus.FullyTyped:
      return 2;
  }
}

// ---------------------------------------------------------------------------
// Deserialise
// ---------------------------------------------------------------------------

/// Error type for deserialisation failures.
class DeserialiseError implements Exception {
  const DeserialiseError(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is DeserialiseError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'IIR deserialise error: $message';
}

/// A simple cursor wrapper over a byte list.
class _Reader {
  _Reader(this.data);

  final List<int> data;
  int pos = 0;

  List<int> readExact(int n) {
    // Dart ints never wrap, so the reference's checked_add guard is
    // unnecessary here — the bounds check below is complete.
    final end = pos + n;
    if (end > data.length) {
      throw DeserialiseError(
        'unexpected end of data at offset $pos '
        '(need $n bytes, have ${data.length - pos})',
      );
    }
    final chunk = data.sublist(pos, end);
    pos = end;
    return chunk;
  }

  int u8() => readExact(1)[0];

  int u32le() {
    final b = readExact(4);
    return ByteData.sublistView(
      Uint8List.fromList(b),
    ).getUint32(0, Endian.little);
  }

  int i64le() {
    final b = readExact(8);
    return ByteData.sublistView(
      Uint8List.fromList(b),
    ).getInt64(0, Endian.little);
  }

  double f64le() {
    final b = readExact(8);
    return ByteData.sublistView(
      Uint8List.fromList(b),
    ).getFloat64(0, Endian.little);
  }

  /// A `u32`-length-prefixed run of raw bytes.
  List<int> bytes() {
    final len = u32le();
    return readExact(len);
  }

  /// `true` once every byte has been read.
  bool get atEnd => pos >= data.length;

  String str() {
    final len = u32le();
    final bytes = readExact(len);
    try {
      return utf8.decode(bytes, allowMalformed: false);
    } on FormatException {
      // Mirror Rust's Utf8Error display exactly (probed against
      // rustc: incomplete sequences print differently from invalid
      // ones, and the error length counts the valid prefix bytes).
      final (index, length) = _firstInvalidUtf8(bytes);
      final detail = length == null
          ? 'incomplete utf-8 byte sequence from index $index'
          : 'invalid utf-8 sequence of $length bytes from index $index';
      throw DeserialiseError('invalid UTF-8: $detail');
    }
  }
}

/// Locate the first invalid UTF-8 sequence: its start index and the
/// length Rust attributes to the error (null for a truncated tail).
(int, int?) _firstInvalidUtf8(List<int> bytes) {
  var i = 0;
  while (i < bytes.length) {
    final b0 = bytes[i];
    int width;
    int min;
    if (b0 < 0x80) {
      i += 1;
      continue;
    } else if (b0 >= 0xC2 && b0 <= 0xDF) {
      width = 2;
      min = 0x80;
    } else if (b0 >= 0xE0 && b0 <= 0xEF) {
      width = 3;
      min = 0x800;
    } else if (b0 >= 0xF0 && b0 <= 0xF4) {
      width = 4;
      min = 0x10000;
    } else {
      return (i, 1);
    }
    var value = b0 & (0xFF >> (width + 1));
    for (var j = 1; j < width; j++) {
      if (i + j >= bytes.length) {
        return (i, null);
      }
      final c = bytes[i + j];
      if (c < 0x80 || c > 0xBF) {
        return (i, j);
      }
      value = (value << 6) | (c & 0x3F);
    }
    if (value < min ||
        value > 0x10FFFF ||
        (value >= 0xD800 && value <= 0xDFFF)) {
      return (i, 1);
    }
    i += width;
  }
  // Unreachable: only called after utf8.decode threw, which implies
  // an invalid sequence exists.
  // coverage:ignore-start
  return (bytes.length, 0);
  // coverage:ignore-end
}

/// Deserialise bytes produced by [serialise] back to an [IIRModule].
///
/// Throws [DeserialiseError] on malformed input.
IIRModule deserialise(List<int> data) {
  final r = _Reader(data);

  final magic = r.readExact(4);
  if (!_bytesEqual(magic, _magic)) {
    throw DeserialiseError(
      'invalid magic bytes: ${_formatBytes(magic)} '
      '(expected ${_formatBytes(_magic)})',
    );
  }

  final major = r.u8();
  final minor = r.u8();
  if (major != _versionMajor || minor > _versionMinorBytes) {
    throw DeserialiseError(
      'unsupported version $major.$minor '
      '(supported: 1.0, 1.1, 1.2, 1.3)',
    );
  }
  final hasLang33 = minor >= 1;
  final hasBytes = minor >= _versionMinorBytes;

  final fnCount = r.u32le();
  final name = r.str();
  final language = r.str();
  final epRaw = r.str();
  final entryPoint = epRaw.isEmpty ? null : epRaw;

  final functions = <IIRFunction>[];
  for (var i = 0; i < fnCount; i++) {
    functions.add(_deserialiseFunction(r, hasBytes));
  }

  final List<IIRExport> exports;
  final List<IIRImport> imports;
  if (hasLang33) {
    exports = _deserialiseExports(r);
    imports = _deserialiseImports(r);
  } else {
    exports = [];
    imports = [];
  }

  void readTag() {
    final tag = r.u8();
    if (tag != _tagStrCeiling) {
      throw DeserialiseError(
        'expected string-ceiling tag 0x12, '
        'got 0x${tag.toRadixString(16).padLeft(2, '0')}',
      );
    }
  }

  final int? strMaxBytes;
  if (minor == _versionMinorStrCeiling) {
    readTag();
    strMaxBytes = r.u32le();
  } else if (minor == _versionMinorBytes) {
    readTag();
    final presence = r.u8();
    if (presence == 0) {
      strMaxBytes = null;
    } else if (presence == 1) {
      strMaxBytes = r.u32le();
    } else {
      throw DeserialiseError(
        'string-ceiling presence byte must be 0 or 1, got $presence',
      );
    }
    if (!r.atEnd) {
      throw DeserialiseError(
        '${r.data.length - r.pos} trailing byte(s) '
        'after the end of a version 1.3 module',
      );
    }
  } else {
    strMaxBytes = null;
  }

  return IIRModule(name: name, language: language)
    ..functions.addAll(functions)
    ..entryPoint = entryPoint
    ..exports.addAll(exports)
    ..imports.addAll(imports)
    ..strMaxBytes = strMaxBytes;
}

bool _bytesEqual(List<int> a, List<int> b) {
  // Unreachable: the only caller compares two 4-byte magic reads
  // (readExact guarantees the length or throws first).
  // coverage:ignore-start
  if (a.length != b.length) {
    return false;
  }
  // coverage:ignore-end
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

String _formatBytes(List<int> bytes) => '[${bytes.join(', ')}]';

/// `hasBytes`: the stream is version 1.3, so operand kind 5 is legal.
IIRFunction _deserialiseFunction(_Reader r, bool hasBytes) {
  final name = r.str();
  final returnType = r.str();
  final paramCount = r.u32le();
  final params = <(String, String)>[];
  for (var i = 0; i < paramCount; i++) {
    final paramName = r.str();
    final paramType = r.str();
    params.add((paramName, paramType));
  }
  final instrCount = r.u32le();
  // Cap register_count like the reference (uncapped values from a
  // crafted binary reach u32::MAX).
  var registerCount = r.u32le();
  if (registerCount > 65536) {
    registerCount = 65536;
  }
  final typeStatus = _byteToTypeStatus(r.u8());

  final instructions = <IIRInstr>[];
  for (var i = 0; i < instrCount; i++) {
    instructions.add(_deserialiseInstr(r, hasBytes));
  }

  return IIRFunction(
    name: name,
    params: params,
    returnType: returnType,
    instructions: instructions,
    registerCount: registerCount,
  )..typeStatus = typeStatus;
}

List<IIRExport> _deserialiseExports(_Reader r) {
  final tag = r.u8();
  if (tag != _tagExports) {
    throw DeserialiseError(
      'expected exports tag 0x10, '
      'got 0x${tag.toRadixString(16).padLeft(2, '0')}',
    );
  }
  final count = r.u32le();
  final exports = <IIRExport>[];
  for (var i = 0; i < count; i++) {
    final functionName = r.str();
    final aliasRaw = r.str();
    exports.add(
      aliasRaw.isEmpty
          ? IIRExport(functionName)
          : IIRExport(functionName).withAlias(aliasRaw),
    );
  }
  return exports;
}

List<IIRImport> _deserialiseImports(_Reader r) {
  final tag = r.u8();
  if (tag != _tagImports) {
    throw DeserialiseError(
      'expected imports tag 0x11, '
      'got 0x${tag.toRadixString(16).padLeft(2, '0')}',
    );
  }
  final count = r.u32le();
  final imports = <IIRImport>[];
  for (var i = 0; i < count; i++) {
    final moduleName = r.str();
    final functionName = r.str();
    final localAliasRaw = r.str();
    final localAlias = localAliasRaw.isEmpty ? null : localAliasRaw;
    final paramCount = r.u32le();
    final paramTypes = <String>[];
    for (var j = 0; j < paramCount; j++) {
      paramTypes.add(r.str());
    }
    final returnType = r.str();
    var import = IIRImport(moduleName, functionName, returnType);
    if (localAlias != null) {
      import = import.withLocalAlias(localAlias);
    }
    import = import.withParams(paramTypes);
    imports.add(import);
  }
  return imports;
}

IIRInstr _deserialiseInstr(_Reader r, bool hasBytes) {
  final op = r.str();
  final hasDest = r.u8();
  final dest = hasDest != 0 ? r.str() : null;
  final typeHint = r.str();
  final srcCount = r.u32le();

  final srcs = <Operand>[];
  for (var i = 0; i < srcCount; i++) {
    final kind = r.u8();
    switch (kind) {
      case 0:
        srcs.add(OpVar(r.str()));
      case 1:
        srcs.add(OpInt(r.i64le()));
      case 2:
        srcs.add(OpFloat(r.f64le()));
      case 3:
        srcs.add(OpBool(r.u8() != 0));
      case 4:
        srcs.add(OpStr(r.str()));
      case 5:
        if (!hasBytes) {
          throw DeserialiseError('unknown operand kind byte: 5');
        }
        srcs.add(OpBytes(r.bytes()));
      default:
        throw DeserialiseError('unknown operand kind byte: $kind');
    }
  }

  return IIRInstr(op: op, dest: dest, srcs: srcs, typeHint: typeHint);
}

FunctionTypeStatus _byteToTypeStatus(int b) {
  switch (b) {
    case 0:
      return FunctionTypeStatus.Untyped;
    case 1:
      return FunctionTypeStatus.PartiallyTyped;
    case 2:
      return FunctionTypeStatus.FullyTyped;
    default:
      throw DeserialiseError('unknown type_status byte: $b');
  }
}
