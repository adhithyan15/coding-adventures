//! Two-pass assembler for Intel 8008 assembly text.
//!
//! Dart lane of the Rust `intel-8008-assembler` crate: `assemble` maps
//! source text to raw binary bytes, mirroring the crate byte for byte,
//! including its quirks (backward `ORG` appends rather than truncating,
//! `ORG` takes its first operand only, duplicate labels silently
//! overwrite). Error messages match the crate's `{:?}` renderings
//! exactly.
//!
//! Unicode fidelity comes from [_unicode_tables.dart]: per-rune case
//! overrides plus full range tables for Debug escaping, whitespace, and
//! label classes, all mechanically derived from the Rust oracle and
//! verified to zero diff over U+0000..U+10FFFF.

part '_unicode_tables.dart';

// ===========================================================================
// AssemblerError — the single error type for all assembly failures
// ===========================================================================

/// An unrecoverable error during assembly.
///
/// Thrown (rather than returned) following Dart convention; [message]
/// carries the exact text the Rust crate renders.
class AssemblerError implements Exception {
  /// The exact error text (the crate's `AssemblerError.0`).
  final String message;

  /// Creates an error with the exact crate message text.
  const AssemblerError(this.message);

  @override
  String toString() => message;
}

// ===========================================================================
// Hardware constants
// ===========================================================================

/// Maximum 14-bit address on the Intel 8008 (16 KB address space).
const _maxAddress = 0x3FFF;

/// Register encoding: B=0, C=1, D=2, E=3, H=4, L=5, M=6 (mem at H:L), A=7.
const _regB = 0;
const _regC = 1;
const _regD = 2;
const _regE = 3;
const _regH = 4;
const _regL = 5;
const _regM = 6;
const _regA = 7;

// ===========================================================================
// Unicode helpers — Rust semantics over Dart strings
// ===========================================================================

/// Binary search over flat start/end range pairs (sorted, disjoint).
bool _inRanges(List<int> ranges, int cp) {
  var lo = 0;
  var hi = ranges.length ~/ 2 - 1;
  while (lo <= hi) {
    final mid = (lo + hi) ~/ 2;
    final s = ranges[mid * 2];
    final e = ranges[mid * 2 + 1];
    if (cp < s) {
      hi = mid - 1;
    } else if (cp > e) {
      lo = mid + 1;
    } else {
      return true;
    }
  }
  return false;
}

/// Rust `char::is_alphabetic` (full label-initial class minus `_`).
bool _isRustAlphabetic(int cp) => _inRanges(_rustAlphaRanges, cp);

/// Rust `char::is_alphanumeric` (full label-continue class minus `_`).
bool _isRustAlphanumeric(int cp) => _inRanges(_rustAlnumRanges, cp);

/// Rust `str::to_uppercase`: per-rune override table, Dart fallback.
///
/// The tables hold exactly the codepoints where Dart differs (proven by
/// full-range census), so the fallback agrees with Rust everywhere else.
/// Lone surrogates pass through (Dart maps them to themselves).
String _rustUpper(String s) {
  final out = StringBuffer();
  for (final r in s.runes) {
    final fix = _rustCaseUpFix[r];
    if (fix != null) {
      out.write(String.fromCharCodes(fix));
    } else {
      out.write(String.fromCharCode(r).toUpperCase());
    }
  }
  return out.toString();
}

/// Rust `str::to_lowercase` (same table-plus-fallback shape as [_rustUpper]).
String _rustLower(String s) {
  final out = StringBuffer();
  for (final r in s.runes) {
    final fix = _rustCaseLoFix[r];
    if (fix != null) {
      out.write(String.fromCharCodes(fix));
    } else {
      out.write(String.fromCharCode(r).toLowerCase());
    }
  }
  return out.toString();
}

/// Trim [_rustWhitespace] runes from either end (never Dart's `trim`,
/// which also strips U+FEFF).
List<int> _trimRunes(List<int> runes, {bool left = true, bool right = true}) {
  var start = 0;
  var end = runes.length;
  if (left) {
    while (start < end && _rustWhitespace.contains(runes[start])) {
      start++;
    }
  }
  if (right) {
    while (end > start && _rustWhitespace.contains(runes[end - 1])) {
      end--;
    }
  }
  return runes.sublist(start, end);
}

/// Rust `str::trim` (the 25-char whitespace set).
String _rustTrim(String s) =>
    String.fromCharCodes(_trimRunes(s.runes.toList()));

/// Rust `str::trim_start`.
String _rustTrimStart(String s) =>
    String.fromCharCodes(_trimRunes(s.runes.toList(), right: false));

/// Rust `str::trim_end`.
String _rustTrimEnd(String s) =>
    String.fromCharCodes(_trimRunes(s.runes.toList(), left: false));

/// Rust `str::lines`: split on `\n`, strip one trailing `\r` each, drop
/// the phantom tail after a final newline. Empty text yields zero lines.
/// (Dart's `LineSplitter` wrongly splits lone `\r`, so it is not used.)
List<String> _rustLines(String text) {
  if (text.isEmpty) {
    return [];
  }
  final lines = text
      .split('\n')
      .map((l) => l.endsWith('\r') ? l.substring(0, l.length - 1) : l)
      .toList();
  if (text.endsWith('\n')) {
    lines.removeLast();
  }
  return lines;
}

/// Short `escape_debug` expansions (the only 2-char P4 forms, proven).
const _shortEscapes = <int, String>{
  0x00: r'\0',
  0x09: r'\t',
  0x0A: r'\n',
  0x0D: r'\r',
  0x22: r'\"',
  0x27: r"\'",
  0x5C: r'\\',
};

/// Rust `char::escape_debug` for one rune.
String _rustDebugChar(int cp) {
  if (!_inRanges(_rustEscapeRanges, cp)) {
    return String.fromCharCode(cp);
  }
  final short = _shortEscapes[cp];
  if (short != null) {
    return short;
  }
  return '\\u{${cp.toRadixString(16)}}';
}

/// Rust `{:?}` for strings: like [_rustDebugChar] but leaves `'` raw.
String _rustDebugString(String s) {
  final out = StringBuffer('"');
  for (final r in s.runes) {
    if (r == 0x27) {
      out.write("'");
    } else {
      out.write(_rustDebugChar(r));
    }
  }
  out.write('"');
  return out.toString();
}

/// Rust `{:?}` for `Vec<String>`: `["a", "b"]`, `[]` when empty.
String _rustDebugStringList(List<String> xs) =>
    '[${xs.map(_rustDebugString).join(', ')}]';

/// Uppercase hex without padding (Rust's `{:X}`).
String _hexUpper(int v) => v.toRadixString(16).toUpperCase();

/// Rust `usize` decimal grammar: optional `+`, ASCII digits, nothing else.
final _decimalRe = RegExp(r'^\+?[0-9]+$');

/// Rust `from_str_radix(_, 16)` grammar: non-empty ASCII hex.
final _hexDigitsRe = RegExp(r'^[0-9A-Fa-f]+$');

bool _isAsciiDigit(int cp) => cp >= 0x30 && cp <= 0x39;

// ===========================================================================
// ParsedLine — structured representation of one source line
// ===========================================================================

/// A single parsed line: label, uppercased mnemonic, operands, raw source.
class _ParsedLine {
  /// Label declared on this line, or null.
  final String? label;

  /// Uppercased opcode / directive, or null if blank.
  final String? mnemonic;

  /// Operand strings in source order (stripped of spaces).
  final List<String> operands;

  /// Original raw line, preserved for diagnostic messages. Never read;
  /// kept to mirror the Rust struct exactly.
  final String source;

  /// Creates a parsed line with all four fields.
  const _ParsedLine({
    required this.label,
    required this.mnemonic,
    required this.operands,
    required this.source,
  });
}

// ===========================================================================
// Lexer — turn each line into a ParsedLine
// ===========================================================================

/// Tokenise a single line of Intel 8008 assembly.
///
/// 1. Strip comments (everything from the first `;` onwards).
/// 2. Strip trailing whitespace.
/// 3. Check for a leading label (`ident:`). If found, consume it.
/// 4. Extract the mnemonic (first whitespace-delimited token).
/// 5. Split the remainder on `,` to get operands.
///
/// `hi(sym)` and `lo(sym)` expressions are kept verbatim; the encoder
/// resolves them during Pass 2.
_ParsedLine _lexLine(String source) {
  // Step 1: strip comment.
  final text = _rustTrimEnd(source.split(';').first);
  // Step 2: strip leading whitespace for label detection.
  final stripped = _rustTrimStart(text);
  // Step 3: check for label (identifier followed immediately by ':').
  final (label, afterLabel) = _parseLabelPrefix(stripped);
  // Step 4: if nothing remains after the label, return a label-only line.
  final rest = _rustTrimStart(afterLabel);
  if (rest.isEmpty) {
    return _ParsedLine(
      label: label,
      mnemonic: null,
      operands: [],
      source: source,
    );
  }
  // Step 5: extract mnemonic (first whitespace-delimited token).
  final runes = rest.runes.toList();
  var idx = runes.length;
  for (var i = 0; i < runes.length; i++) {
    if (_rustWhitespace.contains(runes[i])) {
      idx = i;
      break;
    }
  }
  final mnemonicRaw = String.fromCharCodes(runes.sublist(0, idx));
  final operandText = _rustTrimStart(String.fromCharCodes(runes.sublist(idx)));
  final mnemonic = _rustUpper(mnemonicRaw);
  // Step 6: split operands on comma.
  final operands = <String>[];
  if (operandText.isNotEmpty) {
    for (final part in operandText.split(',')) {
      final t = _rustTrim(part);
      if (t.isNotEmpty) {
        operands.add(t);
      }
    }
  }
  return _ParsedLine(
    label: label,
    mnemonic: mnemonic,
    operands: operands,
    source: source,
  );
}

/// Tokenise every line. Blank and comment-only lines keep line numbering.
List<_ParsedLine> _lexProgram(String text) =>
    _rustLines(text).map(_lexLine).toList();

/// Parse a label prefix `ident:` from the start of [s].
///
/// Returns the label name plus the text after the colon, or `(null, s)`
/// when [s] does not start with one. A label starts with a letter or
/// underscore and continues with identifier characters.
(String?, String) _parseLabelPrefix(String s) {
  if (s.isEmpty) {
    return (null, s);
  }
  final runes = s.runes.toList();
  final first = runes[0];
  if (!_isRustAlphabetic(first) && first != 0x5F) {
    return (null, s);
  }
  var end = runes.length;
  for (var i = 0; i < runes.length; i++) {
    final c = runes[i];
    if (!_isRustAlphanumeric(c) && c != 0x5F) {
      end = i;
      break;
    }
  }
  if (end < runes.length && runes[end] == 0x3A) {
    final name = String.fromCharCodes(runes.sublist(0, end));
    final rest = String.fromCharCodes(runes.sublist(end + 1));
    return (name, rest);
  }
  return (null, s);
}

// ===========================================================================
// Instruction size — needed by Pass 1 before symbols are known
// ===========================================================================

/// Encoded byte size of a mnemonic: 1, 2, 3, or 0 for `ORG`.
int _instructionSize(String mnemonic) {
  switch (mnemonic) {
    // Fixed 1-byte: returns, rotations, halt.
    case 'RFC' ||
        'RET' ||
        'RTC' ||
        'RFZ' ||
        'RTZ' ||
        'RFS' ||
        'RTS' ||
        'RFP' ||
        'RTP' ||
        'RLC' ||
        'RRC' ||
        'RAL' ||
        'RAR' ||
        'HLT':
      return 1;
    // ALU register (Group 10): 1 byte.
    case 'ADD' || 'ADC' || 'SUB' || 'SBB' || 'ANA' || 'XRA' || 'ORA' || 'CMP':
      return 1;
    // MOV, INR, DCR, IN, OUT, RST: 1 byte.
    case 'MOV' || 'INR' || 'DCR' || 'IN' || 'OUT' || 'RST':
      return 1;
    // MVI + ALU immediate: 2 bytes.
    case 'MVI' ||
        'ADI' ||
        'ACI' ||
        'SUI' ||
        'SBI' ||
        'ANI' ||
        'XRI' ||
        'ORI' ||
        'CPI':
      return 2;
    // Jump/call (unconditional + conditional): 3 bytes.
    case 'JMP' ||
        'CAL' ||
        'JFC' ||
        'JTC' ||
        'JFZ' ||
        'JTZ' ||
        'JFS' ||
        'JTS' ||
        'JFP' ||
        'JTP' ||
        'CFC' ||
        'CTC' ||
        'CFZ' ||
        'CTZ' ||
        'CFS' ||
        'CTS' ||
        'CFP' ||
        'CTP':
      return 3;
    // ORG directive: no bytes emitted. Dead in-pipeline (pass 1
    // intercepts ORG before calling); kept to mirror the crate.
    case 'ORG':
      return 0;
    default:
      throw AssemblerError('Unknown mnemonic: ${_rustDebugString(mnemonic)}');
  }
}

// ===========================================================================
// Fixed opcode tables
// ===========================================================================

/// 1-byte opcode for fixed (no-operand) instructions, or null.
int? _fixedOpcode(String mnemonic) {
  switch (mnemonic) {
    // Rotations (Group 00).
    case 'RLC':
      return 0x02;
    case 'RRC':
      return 0x0A;
    case 'RAL':
      return 0x12;
    case 'RAR':
      return 0x1A;
    // Conditional returns (RFC doubles as unconditional RET).
    case 'RFC' || 'RET':
      return 0x03;
    case 'RFZ':
      return 0x0B;
    case 'RFS':
      return 0x13;
    case 'RFP':
      return 0x1B;
    case 'RTC':
      return 0x07;
    case 'RTZ':
      return 0x0F;
    case 'RTS':
      return 0x17;
    case 'RTP':
      return 0x1F;
    // Halt.
    case 'HLT':
      return 0xFF;
    default:
      return null;
  }
}

/// Base opcode for ALU-register instructions (Group 10), or null.
/// Full opcode is `base | reg_code`.
int? _aluRegBase(String mnemonic) {
  switch (mnemonic) {
    case 'ADD':
      return 0x80;
    case 'ADC':
      return 0x88;
    case 'SUB':
      return 0x90;
    case 'SBB':
      return 0x98;
    case 'ANA':
      return 0xA0;
    case 'XRA':
      return 0xA8;
    case 'ORA':
      return 0xB0;
    case 'CMP':
      return 0xB8;
    default:
      return null;
  }
}

/// Opcode byte for ALU-immediate instructions (Group 11), or null.
int? _aluImmOpcode(String mnemonic) {
  switch (mnemonic) {
    case 'ADI':
      return 0xC4;
    case 'ACI':
      return 0xCC;
    case 'SUI':
      return 0xD4;
    case 'SBI':
      return 0xDC;
    case 'ANI':
      return 0xE4;
    case 'XRI':
      return 0xEC;
    case 'ORI':
      return 0xF4;
    case 'CPI':
      return 0xFC;
    default:
      return null;
  }
}

/// First opcode byte for 3-byte jump/call instructions, or null.
int? _jumpCallOpcode(String mnemonic) {
  switch (mnemonic) {
    case 'JMP':
      return 0x7C;
    case 'CAL':
      return 0x7E;
    case 'JFC':
      return 0x40;
    case 'JTC':
      return 0x44;
    case 'JFZ':
      return 0x48;
    case 'JTZ':
      return 0x4C;
    case 'JFS':
      return 0x50;
    case 'JTS':
      return 0x54;
    case 'JFP':
      return 0x58;
    case 'JTP':
      return 0x5C;
    case 'CFC':
      return 0x42;
    case 'CTC':
      return 0x46;
    case 'CFZ':
      return 0x4A;
    case 'CTZ':
      return 0x4E;
    case 'CFS':
      return 0x52;
    case 'CTS':
      return 0x56;
    case 'CFP':
      return 0x5A;
    case 'CTP':
      return 0x5E;
    default:
      return null;
  }
}

// ===========================================================================
// Encoder helpers
// ===========================================================================

/// 8008 register name to its 3-bit code (case-insensitive).
///
/// Note the failure message formats the trimmed, uppercased name — the
/// crate matches on `name.trim().to_uppercase()` and binds that.
int _parseRegister(String name) {
  final upper = _rustUpper(_rustTrim(name));
  switch (upper) {
    case 'B':
      return _regB;
    case 'C':
      return _regC;
    case 'D':
      return _regD;
    case 'E':
      return _regE;
    case 'H':
      return _regH;
    case 'L':
      return _regL;
    case 'M':
      return _regM;
    case 'A':
      return _regA;
    default:
      throw AssemblerError(
        'Invalid 8008 register: ${_rustDebugString(upper)}. '
        'Valid registers: A, B, C, D, E, H, L, M',
      );
  }
}

/// Numeric literal: decimal or `0x`/`0X`-prefixed hex.
///
/// Grammars mirror Rust exactly (`+` allowed on decimal only, ASCII
/// digits only, no underscores). One documented divergence: literals in
/// (2^63, 2^64) fail here with `Invalid ... literal` (Dart ints are
/// 64-bit signed) where the crate parses them and fails later with a
/// range error; values >= 2^64 fail identically in both.
int _parseNumber(String s) {
  final t = _rustTrim(s);
  if (t.startsWith('0x') || t.startsWith('0X')) {
    final hex = t.substring(2);
    if (!_hexDigitsRe.hasMatch(hex)) {
      throw AssemblerError('Invalid hex literal: ${_rustDebugString(t)}');
    }
    try {
      return int.parse(hex, radix: 16);
    } catch (_) {
      throw AssemblerError('Invalid hex literal: ${_rustDebugString(t)}');
    }
  }
  if (!_decimalRe.hasMatch(t)) {
    throw AssemblerError('Invalid numeric literal: ${_rustDebugString(t)}');
  }
  try {
    return int.parse(t);
  } catch (_) {
    throw AssemblerError('Invalid numeric literal: ${_rustDebugString(t)}');
  }
}

/// Resolve an operand: `$` (PC), `hi()`/`lo()`, literal, or label.
///
/// The dispatch order mirrors the crate exactly: `$` first, then hi/lo,
/// then the numeric sniff (`0x`/`0X` prefix, ASCII digit, or `-`), and
/// finally a case-sensitive symbol lookup.
int _resolveOperand(String operand, Map<String, int> symbols, int pc) {
  final s = _rustTrim(operand);
  // `$` = current program counter.
  if (s == r'$') {
    return pc;
  }
  // hi(sym) / lo(sym).
  final hiLo = _resolveHiLo(s, symbols);
  if (hiLo != null) {
    return hiLo;
  }
  // Numeric literals (decimal or hex).
  final runes = s.runes.toList();
  final first = runes.isEmpty ? null : runes[0];
  if (s.startsWith('0x') ||
      s.startsWith('0X') ||
      (first != null && (_isAsciiDigit(first) || first == 0x2D))) {
    return _parseNumber(s);
  }
  // Label reference.
  final addr = symbols[s];
  if (addr == null) {
    throw AssemblerError('Undefined label: ${_rustDebugString(s)}');
  }
  return addr;
}

/// Resolve `hi(sym)` / `lo(sym)` (case-insensitive head, exact symbol).
///
/// Returns null when [s] is not a hi/lo expression. Detection lowercases
/// the whole operand; the symbol is sliced from the original at rune
/// [3, length - 1), which is safe exactly when the match succeeds: a
/// match forces the first three runes to ASCII `h`/`H`, `i`/`I`, `(`
/// (the only producers of lowercase `hi(`) and the last rune to `)`.
int? _resolveHiLo(String s, Map<String, int> symbols) {
  final lower = _rustLower(s);
  final String kind;
  if (lower.startsWith('hi(')) {
    kind = 'hi';
  } else if (lower.startsWith('lo(')) {
    kind = 'lo';
  } else {
    return null;
  }
  if (!lower.endsWith(')')) {
    return null;
  }
  final runes = s.runes.toList();
  final sym = String.fromCharCodes(runes.sublist(3, runes.length - 1));
  final addr = symbols[sym];
  if (addr == null) {
    throw AssemblerError(
      'Undefined label in ${_rustDebugString(s)}: ${_rustDebugString(sym)}',
    );
  }
  // High 6 bits of the 14-bit address, or the low 8 bits.
  return kind == 'hi' ? (addr >> 8) & 0x3F : addr & 0xFF;
}

/// Require [value] within `[lo, hi]` (inclusive).
void _checkRange(String name, int value, int lo, int hi) {
  if (value < lo || value > hi) {
    throw AssemblerError(
      '$name value $value (0x${_hexUpper(value)}) is out of range '
      '[$lo, $hi] (0x${_hexUpper(lo)}..0x${_hexUpper(hi)})',
    );
  }
}

/// Require exactly [count] operands.
void _expectOperands(String mnemonic, List<String> operands, int count) {
  if (operands.length != count) {
    throw AssemblerError(
      '$mnemonic expects $count operand(s), got ${operands.length}: '
      '${_rustDebugStringList(operands)}',
    );
  }
}

// ===========================================================================
// Main instruction encoder (Pass 2)
// ===========================================================================

/// Encode one instruction: validate, resolve, range-check, emit bytes.
///
/// Address encoding for 3-byte instructions is
/// `[opcode, addr & 0xFF, (addr >> 8) & 0x3F]`.
List<int> _encodeInstruction(
  String mnemonic,
  List<String> operands,
  Map<String, int> symbols,
  int pc,
) {
  // ORG directive — emits nothing. Dead in-pipeline (pass 2 intercepts
  // ORG before encoding); kept to mirror the crate.
  if (mnemonic == 'ORG') {
    return [];
  }
  // Fixed 1-byte instructions (no operands).
  final fixed = _fixedOpcode(mnemonic);
  if (fixed != null) {
    _expectOperands(mnemonic, operands, 0);
    return [fixed];
  }
  // MOV dst, src (Group 01: 0x40 | dst<<3 | src).
  if (mnemonic == 'MOV') {
    _expectOperands(mnemonic, operands, 2);
    final dst = _parseRegister(operands[0]);
    final src = _parseRegister(operands[1]);
    return [0x40 | (dst << 3) | src];
  }
  // MVI r, d8 (Group 00: (r<<3) | 0x06, d8).
  if (mnemonic == 'MVI') {
    _expectOperands(mnemonic, operands, 2);
    final r = _parseRegister(operands[0]);
    final d8 = _resolveOperand(operands[1], symbols, pc);
    _checkRange('$mnemonic immediate', d8, 0, 255);
    return [(r << 3) | 0x06, d8];
  }
  // INR r (Group 00: r<<3).
  if (mnemonic == 'INR') {
    _expectOperands(mnemonic, operands, 1);
    final r = _parseRegister(operands[0]);
    return [r << 3];
  }
  // DCR r (Group 00: (r<<3) | 0x01).
  if (mnemonic == 'DCR') {
    _expectOperands(mnemonic, operands, 1);
    final r = _parseRegister(operands[0]);
    return [(r << 3) | 0x01];
  }
  // RST n: jump to n×8 (n must be 0–7).
  if (mnemonic == 'RST') {
    _expectOperands(mnemonic, operands, 1);
    final n = _resolveOperand(operands[0], symbols, pc);
    _checkRange('RST n', n, 0, 7);
    return [(n << 3) | 0x05];
  }
  // ALU register operations (Group 10): base | reg.
  final aluReg = _aluRegBase(mnemonic);
  if (aluReg != null) {
    _expectOperands(mnemonic, operands, 1);
    final r = _parseRegister(operands[0]);
    return [aluReg | r];
  }
  // ALU immediate operations (Group 11): [opcode, d8].
  final aluImm = _aluImmOpcode(mnemonic);
  if (aluImm != null) {
    _expectOperands(mnemonic, operands, 1);
    final d8 = _resolveOperand(operands[0], symbols, pc);
    _checkRange('$mnemonic immediate', d8, 0, 255);
    return [aluImm, d8];
  }
  // IN p: 0x41 | (p<<3), p = 0–7.
  if (mnemonic == 'IN') {
    _expectOperands(mnemonic, operands, 1);
    final p = _resolveOperand(operands[0], symbols, pc);
    _checkRange('IN port', p, 0, 7);
    return [0x41 | (p << 3)];
  }
  // OUT p: p<<1, p = 0–23.
  if (mnemonic == 'OUT') {
    _expectOperands(mnemonic, operands, 1);
    final p = _resolveOperand(operands[0], symbols, pc);
    _checkRange('OUT port', p, 0, 23);
    return [p << 1];
  }
  // 3-byte jump and call instructions.
  final jumpCall = _jumpCallOpcode(mnemonic);
  if (jumpCall != null) {
    _expectOperands(mnemonic, operands, 1);
    final addr = _resolveOperand(operands[0], symbols, pc);
    _checkRange('$mnemonic address', addr, 0, _maxAddress);
    final lo8 = addr & 0xFF;
    final hi6 = (addr >> 8) & 0x3F;
    return [jumpCall, lo8, hi6];
  }
  // Dead in-pipeline: pass 1 sizes every non-ORG line via _instructionSize
  // first, whose default arm throws for unknown mnemonics — encoding is only
  // reached for known ones. Kept (as the crate keeps it) as the totality
  // completer so the function end is provably unreachable, not unhandled.
  throw AssemblerError('Unknown mnemonic: ${_rustDebugString(mnemonic)}');
}

// ===========================================================================
// Pass 1 — build the symbol table
// ===========================================================================

/// Collect all label addresses.
///
/// `ORG addr` sets PC; a label records the PC before its line's
/// instruction advances it; duplicate labels silently overwrite (last
/// wins, as with the crate's `HashMap::insert`).
Map<String, int> _pass1(List<_ParsedLine> lines) {
  final symbols = <String, int>{};
  var pc = 0;
  for (final line in lines) {
    final label = line.label;
    if (label != null) {
      symbols[label] = pc;
    }
    final mnemonic = line.mnemonic;
    if (mnemonic == null) {
      continue; // Blank or comment-only.
    }
    if (mnemonic == 'ORG') {
      if (line.operands.isEmpty) {
        throw const AssemblerError('ORG requires an address operand');
      }
      final addr = _parseNumber(line.operands[0]);
      if (addr > _maxAddress) {
        throw AssemblerError(
          'ORG address 0x${_hexUpper(addr)} exceeds Intel 8008 address '
          'space (max 0x${_hexUpper(_maxAddress)})',
        );
      }
      pc = addr;
      continue;
    }
    pc += _instructionSize(mnemonic);
  }
  return symbols;
}

// ===========================================================================
// Pass 2 — emit bytes
// ===========================================================================

/// Encode instructions using the completed symbol table.
///
/// `ORG` pads forward with `0xFF`. A backward `ORG` only moves PC back
/// and later bytes append — the crate's docs claim truncation, but the
/// code never truncates, and the code is mirrored here.
List<int> _pass2(List<_ParsedLine> lines, Map<String, int> symbols) {
  final output = <int>[];
  var pc = 0;
  for (final line in lines) {
    final mnemonic = line.mnemonic;
    if (mnemonic == null) {
      continue;
    }
    if (mnemonic == 'ORG') {
      if (line.operands.isEmpty) {
        throw const AssemblerError('ORG requires an address operand');
      }
      final orgAddr = _parseNumber(line.operands[0]);
      // Dead in-pipeline: pass 1 throws on this same pure condition over the
      // same operand before pass 2 runs, so orgAddr > max is unreachable
      // here. Kept to mirror the crate's re-validation.
      if (orgAddr > _maxAddress) {
        throw AssemblerError(
          'ORG address 0x${_hexUpper(orgAddr)} exceeds Intel 8008 address '
          'space (max 0x${_hexUpper(_maxAddress)})',
        );
      }
      if (orgAddr > pc) {
        output.addAll(List.filled(orgAddr - pc, 0xFF));
      }
      pc = orgAddr;
      continue;
    }
    final encoded = _encodeInstruction(mnemonic, line.operands, symbols, pc);
    pc += encoded.length;
    output.addAll(encoded);
  }
  return output;
}

// ===========================================================================
// Public API
// ===========================================================================

/// Two-pass Intel 8008 assembler.
///
/// Stateless between calls — each [assemble] gets a fresh symbol table
/// and program counter, so one instance serves many programs.
class Intel8008Assembler {
  /// Creates a reusable assembler instance.
  const Intel8008Assembler();

  /// Assemble [text] into binary bytes.
  ///
  /// Throws [AssemblerError] on unknown mnemonics, undefined labels,
  /// out-of-range values, or wrong operand counts.
  List<int> assemble(String text) {
    final lines = _lexProgram(text);
    final symbols = _pass1(lines);
    return _pass2(lines, symbols);
  }
}

/// Assemble Intel 8008 assembly source [text] into binary bytes.
///
/// Convenience wrapper around [Intel8008Assembler.assemble].
///
/// Resource note for embedders: one forward `ORG` pads up to 16,383 bytes,
/// and a backward `ORG` rewinds the address counter without truncating, so
/// alternating backward/forward `ORG` directives emit ~16 KB per cycle
/// (worst case ~1000x the source bytes, linear in input). This mirrors the
/// source crate exactly; cap untrusted input length before calling.
List<int> assemble(String text) => const Intel8008Assembler().assemble(text);
