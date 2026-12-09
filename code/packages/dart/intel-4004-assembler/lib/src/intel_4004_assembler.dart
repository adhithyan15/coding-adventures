/// Intel 4004 two-pass assembler, ported rung-for-rung from the
/// `intel-4004-assembler` Rust crate: lex each line into an optional
/// label, an uppercased mnemonic, and comma-separated operands; pass 1
/// records label addresses and validates sizes; pass 2 emits bytes.
/// `ORG` sets the location counter (zero-filling forward, never
/// backward); `JCN` refuses targets outside its own 256-byte page.
library;

import 'dart:convert';

/// An assembly failure. Thrown (not returned): the reference reports
/// errors as `Result` values, and Dart spells that channel as a throw.
/// `toString` is the `Display` mirror (the raw message); [debugName] is
/// the `Debug` mirror (`AssemblerError("...")` with `{:?}` escaping).
class AssemblerError implements Exception {
  const AssemblerError(this.message);

  /// The raw failure text, exactly as the reference formats it.
  final String message;

  @override
  String toString() => message;

  /// The reference `Debug` spelling: `AssemblerError("...")`.
  String get debugName => 'AssemblerError("${_debugEscape(message)}")';

  @override
  bool operator ==(Object other) =>
      other is AssemblerError && other.message == message;

  @override
  int get hashCode => message.hashCode;
}

/// The assembler itself. Stateless (the reference is a unit struct),
/// so one constant instance serves every call.
class Intel4004Assembler {
  const Intel4004Assembler();

  /// Assembles [text] into 4004 machine-code bytes, or throws the
  /// first [AssemblerError] the reference would report.
  List<int> assemble(String text) {
    final lines = _lexProgram(text);
    final symbols = _pass1(lines);
    return _pass2(lines, symbols);
  }

  @override
  String toString() => 'Intel4004Assembler';
}

/// Assembles [text] into 4004 machine-code bytes (see
/// [Intel4004Assembler.assemble]).
List<int> assemble(String text) => const Intel4004Assembler().assemble(text);

// ---------------------------------------------------------------------------
// Whitespace: exactly Rust `char::is_whitespace` (the Unicode
// White_Space property, 25 members, probed over every scalar).
// Dart's `trim`/`\s` differ (they strip U+FEFF and miss U+0085),
// so the set is spelled out instead of trusted.
// ---------------------------------------------------------------------------

/// Whether [rune] is whitespace in the reference lexer.
bool _isRustWs(int rune) =>
    (rune >= 0x09 && rune <= 0x0D) ||
    rune == 0x20 ||
    rune == 0x85 ||
    rune == 0xA0 ||
    rune == 0x1680 ||
    (rune >= 0x2000 && rune <= 0x200A) ||
    rune == 0x2028 ||
    rune == 0x2029 ||
    rune == 0x202F ||
    rune == 0x205F ||
    rune == 0x3000;

/// The reference `str::trim`: strips Rust whitespace at both ends.
String _rustTrim(String s) {
  final runes = s.runes.toList();
  var lo = 0;
  var hi = runes.length;
  while (lo < hi && _isRustWs(runes[lo])) {
    lo++;
  }
  while (hi > lo && _isRustWs(runes[hi - 1])) {
    hi--;
  }
  return String.fromCharCodes(runes.sublist(lo, hi));
}

/// The first whitespace-delimited token of [rest], which is trimmed
/// and non-empty, so its first rune is never whitespace.
String _firstToken(String rest) {
  var end = 0;
  for (final rune in rest.runes) {
    if (_isRustWs(rune)) {
      break;
    }
    end += rune > 0xFFFF ? 2 : 1;
  }
  return rest.substring(0, end);
}

// ---------------------------------------------------------------------------
// Uppercasing: Dart's `toUpperCase` only applies single-character
// mappings, while Rust's applies the nine 1-to-N expansions below
// (all probed, with byte lengths). The pre-pass rewrites those nine
// before uppercasing, so every other scalar takes the same 1-to-1
// path on both sides.
// ---------------------------------------------------------------------------

/// The reference `str::to_uppercase` for mnemonic tokens.
String _rustUpper(String token) {
  final out = StringBuffer();
  for (final rune in token.runes) {
    switch (rune) {
      case 0xDF:
        out.write('SS');
      case 0x149:
        out.write('\u{2BC}N');
      case 0xFB00:
        out.write('FF');
      case 0xFB01:
        out.write('FI');
      case 0xFB02:
        out.write('FL');
      case 0xFB03:
        out.write('FFI');
      case 0xFB04:
        out.write('FFL');
      case 0xFB05:
        out.write('ST');
      case 0xFB06:
        out.write('ST');
      default:
        out.writeCharCode(rune);
    }
  }
  return out.toString().toUpperCase();
}

/// One lexed source line: an optional label, an uppercased mnemonic,
/// and trimmed non-empty comma-separated operands.
class _ParsedLine {
  String label = '';
  String mnemonic = '';
  List<String> operands = [];
}

/// Splits [text] into lexed lines: `CRLF` becomes `LF`, the first
/// `;` starts a comment, the first `:` may introduce a label when
/// its prefix holds no space or tab, and the rest splits into the
/// uppercased mnemonic plus operands.
List<_ParsedLine> _lexProgram(String text) {
  final out = <_ParsedLine>[];
  for (final raw in text.replaceAll('\r\n', '\n').split('\n')) {
    final line = _rustTrim(raw.split(';').first);
    if (line.isEmpty) {
      out.add(_ParsedLine());
      continue;
    }
    var label = '';
    var rest = line;
    final colon = line.indexOf(':');
    if (colon >= 0) {
      final prefix = _rustTrim(line.substring(0, colon));
      // The reference checks SPACE and TAB only here: vertical-tab
      // and form-feed are whitespace everywhere else but legal
      // inside a label prefix.
      if (!prefix.contains(' ') && !prefix.contains('\t')) {
        label = prefix;
        rest = _rustTrim(line.substring(colon + 1));
      }
    }
    if (rest.isEmpty) {
      out.add(_ParsedLine()..label = label);
      continue;
    }
    final mnemonic = _rustUpper(_firstToken(rest));
    // Byte-exact operand slice: the reference indexes `rest` by the
    // UPPERCASED mnemonic's byte length, so a shrinking mapping
    // (U+0131 dotless-i to `I`) can land mid-character and a growing one
    // (U+0149 to U+02BC+N) can overrun the line; both panic there.
    // The port throws StateError on exactly those inputs.
    final restBytes = utf8.encode(rest);
    final upperLength = utf8.encode(mnemonic).length;
    String operandText;
    try {
      operandText = _rustTrim(utf8.decode(restBytes.sublist(upperLength)));
    } on RangeError {
      throw StateError(
        'uppercased mnemonic overruns the line; '
        'the Rust reference panics here',
      );
    } on FormatException {
      throw StateError(
        'uppercased mnemonic splits a character; '
        'the Rust reference panics here',
      );
    }
    final operands = operandText.isEmpty
        ? <String>[]
        : operandText
            .split(',')
            .map(_rustTrim)
            .where((operand) => operand.isNotEmpty)
            .toList();
    out.add(
      _ParsedLine()
        ..label = label
        ..mnemonic = mnemonic
        ..operands = operands,
    );
  }
  return out;
}

/// Pass 1: records every label at the current location counter
/// (duplicate labels overwrite: the last occurrence wins) and adds
/// each instruction's size, following `ORG` directives.
Map<String, int> _pass1(List<_ParsedLine> lines) {
  final symbols = <String, int>{};
  var pc = 0;
  for (final line in lines) {
    if (line.label.isNotEmpty) {
      symbols[line.label] = pc;
    }
    if (line.mnemonic.isEmpty) {
      continue;
    }
    if (line.mnemonic == 'ORG') {
      if (line.operands.isEmpty) {
        throw const AssemblerError('ORG requires an operand');
      }
      final address = _parseNumber(line.operands.first);
      if (address == null) {
        throw AssemblerError("Invalid number: '${line.operands.first}'");
      }
      pc = address;
      continue;
    }
    pc += _instructionSize(line.mnemonic);
  }
  return symbols;
}

/// Pass 2: emits bytes, zero-filling forward over `ORG` gaps. A
/// backward `ORG` fills nothing: the counter never moves back.
List<int> _pass2(List<_ParsedLine> lines, Map<String, int> symbols) {
  final output = <int>[];
  var pc = 0;
  for (final line in lines) {
    if (line.mnemonic.isEmpty) {
      continue;
    }
    if (line.mnemonic == 'ORG') {
      // These two guards cannot fire: pass 1 validates every ORG
      // line on these same lines first. Kept to mirror the
      // reference rung-for-rung; they throw its exact texts as
      // self-consistency tripwires.
      if (line.operands.isEmpty) {
        throw const AssemblerError('ORG requires an operand');
      }
      final address = _parseNumber(line.operands.first);
      if (address == null) {
        throw AssemblerError("Invalid number: '${line.operands.first}'");
      }
      while (pc < address) {
        output.add(0);
        pc++;
      }
      continue;
    }
    final encoded = _encodeInstruction(
      line.mnemonic,
      line.operands,
      symbols,
      pc,
    );
    pc += encoded.length;
    output.addAll(encoded);
  }
  return output;
}

/// The one-byte accumulator-group opcodes (`0xF0`–`0xFD`), or null
/// for any other mnemonic. Operands are ignored, never checked.
int? _accumulatorOpcode(String mnemonic) {
  switch (mnemonic) {
    case 'CLB':
      return 0xF0;
    case 'CLC':
      return 0xF1;
    case 'IAC':
      return 0xF2;
    case 'CMC':
      return 0xF3;
    case 'CMA':
      return 0xF4;
    case 'RAL':
      return 0xF5;
    case 'RAR':
      return 0xF6;
    case 'TCC':
      return 0xF7;
    case 'DAC':
      return 0xF8;
    case 'TCS':
      return 0xF9;
    case 'STC':
      return 0xFA;
    case 'DAA':
      return 0xFB;
    case 'KBP':
      return 0xFC;
    case 'DCL':
      return 0xFD;
    default:
      return null;
  }
}

/// The encoded length of one instruction: 1 for the accumulator
/// group and the single-byte mnemonics, 2 for the rest.
int _instructionSize(String mnemonic) {
  if (_accumulatorOpcode(mnemonic) != null) {
    return 1;
  }
  switch (mnemonic) {
    case 'NOP':
    case 'HLT':
    case 'WRM':
    case 'LDM':
    case 'BBL':
    case 'INC':
    case 'ADD':
    case 'SUB':
    case 'LD':
    case 'XCH':
    case 'SRC':
    case 'FIN':
    case 'JIN':
      return 1;
    case 'JCN':
    case 'FIM':
    case 'JUN':
    case 'JMS':
    case 'ISZ':
    case 'ADD_IMM':
      return 2;
    default:
      throw AssemblerError("Unknown mnemonic: '$mnemonic'");
  }
}

/// Encodes one validated instruction. Every `u8` operation wraps
/// exactly as the reference's release-mode arithmetic does, and
/// every error check runs in the reference's order (arity before
/// values; for `JCN` the target resolves before the page check,
/// which runs before the condition resolves; for `ISZ` the address
/// resolves before the register parses; for `ADD_IMM` the register
/// parses before the immediate resolves).
List<int> _encodeInstruction(
  String mnemonic,
  List<String> operands,
  Map<String, int> symbols,
  int pc,
) {
  final accumulator = _accumulatorOpcode(mnemonic);
  if (accumulator != null) {
    return [accumulator];
  }
  switch (mnemonic) {
    case 'NOP':
      return [0x00];
    case 'HLT':
      return [0x01];
    case 'WRM':
      return [0xE0];
    case 'LDM':
      return [
        0xD0 | (_resolveOperand(_one(operands, mnemonic), symbols) & 0xF),
      ];
    case 'BBL':
      return [
        0xC0 | (_resolveOperand(_one(operands, mnemonic), symbols) & 0xF),
      ];
    case 'INC':
      return [0x60 | _parseRegister(_one(operands, mnemonic))];
    case 'ADD':
      return [0x80 | _parseRegister(_one(operands, mnemonic))];
    case 'SUB':
      return [0x90 | _parseRegister(_one(operands, mnemonic))];
    case 'LD':
      return [0xA0 | _parseRegister(_one(operands, mnemonic))];
    case 'XCH':
      return [0xB0 | _parseRegister(_one(operands, mnemonic))];
    case 'SRC':
      return [0x20 | ((2 * _parsePair(_one(operands, mnemonic)) + 1) & 0xFF)];
    case 'FIN':
      return [0x30 | ((2 * _parsePair(_one(operands, mnemonic))) & 0xFF)];
    case 'JIN':
      return [0x30 | ((2 * _parsePair(_one(operands, mnemonic)) + 1) & 0xFF)];
    case 'FIM':
      if (operands.length != 2) {
        throw AssemblerError(
          'FIM expects 2 operand(s), got ${operands.length}',
        );
      }
      return [
        0x20 | ((2 * _parsePair(operands[0])) & 0xFF),
        _resolveOperand(operands[1], symbols) & 0xFF,
      ];
    case 'JCN':
      if (operands.length != 2) {
        throw AssemblerError(
          'JCN expects 2 operand(s), got ${operands.length}',
        );
      }
      // The target is only the low byte; the page comes from the
      // address after the JCN itself. A cross-page target would
      // silently jump elsewhere, so the reference refuses it.
      final target = _resolveOperand(operands[1], symbols);
      if ((target & 0xF00) != ((pc + 2) & 0xF00)) {
        throw AssemblerError(
          'JCN target ${_hex5(target)} is outside the page of the JCN '
          'at ${_hex5(pc)}; JCN reaches only its own 256-byte page',
        );
      }
      return [
        0x10 | (_resolveOperand(operands[0], symbols) & 0xF),
        target & 0xFF,
      ];
    case 'JUN':
      final jun = _resolveOperand(_one(operands, mnemonic), symbols);
      return [0x40 | ((jun >> 8) & 0xF), jun & 0xFF];
    case 'JMS':
      final jms = _resolveOperand(_one(operands, mnemonic), symbols);
      return [0x50 | ((jms >> 8) & 0xF), jms & 0xFF];
    case 'ISZ':
      if (operands.length != 2) {
        throw AssemblerError(
          'ISZ expects 2 operand(s), got ${operands.length}',
        );
      }
      final address = _resolveOperand(operands[1], symbols);
      return [0x70 | _parseRegister(operands[0]), address & 0xFF];
    case 'ADD_IMM':
      if (operands.length != 3) {
        throw AssemblerError(
          'ADD_IMM expects 3 operand(s), got ${operands.length}',
        );
      }
      final register = _parseRegister(operands[1]);
      final immediate = _resolveOperand(operands[2], symbols);
      return [0xD0 | (immediate & 0xF), 0x80 | register];
    default:
      // Unreachable by proof: pass 1 runs `_instructionSize` over
      // these same lines first and rejects every unknown mnemonic,
      // so pass 2 only encodes validated ones. Kept (rather than
      // removed) because Dart switches over strings must be
      // exhaustive; it throws the reference's exact text as a
      // self-consistency tripwire.
      throw AssemblerError("Unknown mnemonic: '$mnemonic'");
  }
}

/// The single operand of a one-operand instruction, arity-checked.
String _one(List<String> operands, String mnemonic) {
  if (operands.length != 1) {
    throw AssemblerError(
      '$mnemonic expects 1 operand(s), got ${operands.length}',
    );
  }
  return operands[0];
}

final _decOnly = RegExp(r'^[0-9]+$');
final _hexOnly = RegExp(r'^[0-9a-fA-F]+$');
final _leadingZeros = RegExp(r'^0+');
final _leadingR = RegExp(r'^R+');
final _leadingP = RegExp(r'^P+');

/// Parses an unsigned decimal literal exactly as the reference's
/// `parse::<u8>()`/`parse::<u16>()` does: one optional leading `+`,
/// ASCII digits only (leading zeros fine), rejecting overflow —
/// or returns null. Leading zeros strip before the length check so
/// `"000...025"` stays valid while huge digit runs cannot overflow
/// `int.parse`.
int? _parseUnsigned(String text, int max) {
  var s = text;
  if (s.startsWith('+')) {
    s = s.substring(1);
  }
  if (!_decOnly.hasMatch(s)) {
    return null;
  }
  s = s.replaceFirst(_leadingZeros, '');
  if (s.isEmpty) {
    return 0;
  }
  if (s.length > 5) {
    return null;
  }
  final value = int.parse(s);
  return value <= max ? value : null;
}

/// Parses an unsigned hex body exactly as `u16::from_str_radix(16)`
/// does (one optional leading `+` included), or returns null.
int? _parseHexBody(String text) {
  var s = text;
  if (s.startsWith('+')) {
    s = s.substring(1);
  }
  if (!_hexOnly.hasMatch(s)) {
    return null;
  }
  s = s.replaceFirst(_leadingZeros, '');
  if (s.isEmpty) {
    return 0;
  }
  if (s.length > 4) {
    return null;
  }
  return int.parse(s, radix: 16);
}

/// Parses a register operand: trims, strips every leading `R`
/// (uppercase only — a lowercase `r` is an error), then parses a
/// `u8` with no range check beyond 255.
int _parseRegister(String text) {
  final value = _parseUnsigned(
    _rustTrim(text).replaceFirst(_leadingR, ''),
    255,
  );
  if (value == null) {
    throw AssemblerError("Invalid register: '$text'");
  }
  return value;
}

/// Parses a register-pair operand: trims, strips every leading `P`,
/// then parses a `u8`.
int _parsePair(String text) {
  final value = _parseUnsigned(
    _rustTrim(text).replaceFirst(_leadingP, ''),
    255,
  );
  if (value == null) {
    throw AssemblerError("Invalid register pair: '$text'");
  }
  return value;
}

/// Parses a numeric literal: `0x`-prefixed hex (lowercase `x` only —
/// `0X1F` is a decimal parse error, exactly as the reference's
/// case-sensitive `strip_prefix` behaves) or decimal, 16 bits.
/// Returns null when the text is not a number.
int? _parseNumber(String text) {
  final trimmed = _rustTrim(text);
  if (trimmed.startsWith('0x')) {
    return _parseHexBody(trimmed.substring(2));
  }
  return _parseUnsigned(trimmed, 0xFFFF);
}

/// Resolves an operand to 16 bits: a numeric literal wins (a label
/// spelled like a number is unreachable), else a trimmed symbol
/// lookup truncated to 16 bits. The reference takes an unused
/// program counter here; the port omits that dead parameter.
int _resolveOperand(String text, Map<String, int> symbols) {
  final number = _parseNumber(text);
  if (number != null) {
    return number;
  }
  final value = symbols[_rustTrim(text)];
  if (value == null) {
    throw AssemblerError("Unknown symbol: '$text'");
  }
  return value & 0xFFFF;
}

/// The reference `{:#05x}`: lowercase hex with a `0x` prefix, padded
/// to five characters total (longer values print unpadded).
String _hex5(int value) => '0x${value.toRadixString(16).padLeft(3, '0')}';

// ---------------------------------------------------------------------------
// `{:?}` string escaping for `AssemblerError`'s Debug mirror. Short
// forms only for `"`, `\`, newline, CR, tab, NUL; every other
// non-printable scalar is `\u{hex}` in lowercase minimal hex. The
// table below is the probe-verified transcription shared across
// lanes; unassigned (Cn) scalars are its documented boundary.
// ---------------------------------------------------------------------------

/// Escapes [s] exactly as Rust's `{:?}` does.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Whether [rune] is a printable-ASCII-excepted scalar that Rust's
/// `escape_debug` still renders as `\u{hex}`.
bool _isUnprintable(int rune) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (rune >= range.$1 && rune <= range.$2) {
      return true;
    }
  }
  return (rune & 0xFFFF) >= 0xFFFE;
}
