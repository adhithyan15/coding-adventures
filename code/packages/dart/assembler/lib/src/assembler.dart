/// ARM assembly parser and 32-bit binary encoder.
library;

// ─── Whitespace (exact Rust `char::is_whitespace` set) ─────────────────

/// Whether [rune] is Rust `White_Space` (what `trim` and
/// `splitn(is_whitespace)` use). Dart's `trim`/`\s` differ on NEL and
/// U+FEFF, so the set is spelled out.
bool _isRustWhitespace(int rune) {
  if (rune == 0x09 ||
      rune == 0x0A ||
      rune == 0x0B ||
      rune == 0x0C ||
      rune == 0x0D ||
      rune == 0x20 ||
      rune == 0x85 ||
      rune == 0xA0 ||
      rune == 0x1680 ||
      rune == 0x2028 ||
      rune == 0x2029 ||
      rune == 0x202F ||
      rune == 0x205F ||
      rune == 0x3000) {
    return true;
  }
  return rune >= 0x2000 && rune <= 0x200A;
}

/// Trims Rust whitespace from both ends, like `str::trim`.
String _rustTrim(String s) {
  final runes = s.runes.toList();
  var start = 0;
  var end = runes.length;
  while (start < end && _isRustWhitespace(runes[start])) {
    start++;
  }
  while (end > start && _isRustWhitespace(runes[end - 1])) {
    end--;
  }
  return String.fromCharCodes(runes.sublist(start, end));
}

// ─── u32 parsing (exact Rust `parse::<u32>` / `from_str_radix`) ─────────

/// Parses [s] as Rust would into a u32: one optional leading `+`,
/// ASCII digits only (hex digits when [radix] is 16), range-checked
/// to 32 bits. Returns null otherwise.
///
/// `int.tryParse` is NOT used: it trims whitespace (Rust rejects it)
/// and admits 64-bit values (Rust rejects the overflow).
int? _parseU32(String s, int radix) {
  var digits = s;
  if (digits.startsWith('+')) {
    digits = digits.substring(1);
  }
  if (digits.isEmpty) return null;
  var value = 0;
  for (final c in digits.codeUnits) {
    final int d;
    if (c >= 0x30 && c <= 0x39) {
      d = c - 0x30;
    } else if (radix == 16 && c >= 0x61 && c <= 0x66) {
      d = c - 0x61 + 10;
    } else if (radix == 16 && c >= 0x41 && c <= 0x46) {
      d = c - 0x41 + 10;
    } else {
      return null;
    }
    value = value * radix + d;
    if (value > 0xFFFFFFFF) return null;
  }
  return value;
}

// ─── Registers and immediates ───────────────────────────────────────────

/// Parses `R0`..`R15` (plus `SP`/`LR`/`PC`) to a register index.
int? _parseRegister(String s) {
  final upper = _rustTrim(s).toUpperCase();
  switch (upper) {
    case 'SP':
      return 13;
    case 'LR':
      return 14;
    case 'PC':
      return 15;
  }
  if (upper.startsWith('R')) {
    final n = _parseU32(upper.substring(1), 10);
    if (n != null && n <= 15) return n;
  }
  return null;
}

/// Parses `#42`, `#0xFF` (or a bare number) to a u32.
int? _parseImmediate(String s) {
  var rest = _rustTrim(s);
  if (rest.startsWith('#')) {
    rest = _rustTrim(rest.substring(1));
  }
  if (rest.startsWith('0x') || rest.startsWith('0X')) {
    return _parseU32(rest.substring(2), 16);
  }
  return _parseU32(rest, 10);
}

// ─── ARM opcodes ────────────────────────────────────────────────────────

/// ARM data-processing opcodes (bits 24-21), matching the ARM manual.
enum ArmOpcode {
  /// Bitwise AND.
  and(0x0),

  /// Bitwise exclusive OR.
  eor(0x1),

  /// Subtract.
  sub(0x2),

  /// Reverse subtract.
  rsb(0x3),

  /// Add.
  add(0x4),

  /// Compare (sets flags, discards result).
  cmp(0xA),

  /// Bitwise OR.
  orr(0xC),

  /// Move.
  mov(0xD);

  const ArmOpcode(this.value);

  /// The 4-bit opcode value.
  final int value;
}

/// Opcode by mnemonic (the reference spells this as a match; a map
/// is the same total lookup without a dead fallthrough line).
const _mnemonicToOpcode = {
  'AND': ArmOpcode.and,
  'EOR': ArmOpcode.eor,
  'SUB': ArmOpcode.sub,
  'RSB': ArmOpcode.rsb,
  'ADD': ArmOpcode.add,
  'CMP': ArmOpcode.cmp,
  'ORR': ArmOpcode.orr,
  'MOV': ArmOpcode.mov,
};

/// Looks up an opcode from its mnemonic (case-insensitive).
ArmOpcode? _lookupOpcode(String mnemonic) =>
    _mnemonicToOpcode[mnemonic.toUpperCase()];

// ─── Parsed instructions ────────────────────────────────────────────────

/// A parsed but not yet encoded ARM instruction.
sealed class ArmInstruction {
  const ArmInstruction();
}

/// A data-processing instruction (ADD, SUB, MOV, CMP, AND, ORR, ...).
final class DataProcessing extends ArmInstruction {
  const DataProcessing({
    required this.opcode,
    required this.rd,
    required this.rn,
    required this.operand2,
    required this.setFlags,
  });

  /// The operation.
  final ArmOpcode opcode;

  /// Destination register (null for CMP).
  final int? rd;

  /// First source register (null for MOV).
  final int? rn;

  /// Second operand.
  final Operand2 operand2;

  /// Whether to update condition flags (the `S` suffix).
  final bool setFlags;

  @override
  bool operator ==(Object other) =>
      other is DataProcessing &&
      other.opcode == opcode &&
      other.rd == rd &&
      other.rn == rn &&
      other.operand2 == operand2 &&
      other.setFlags == setFlags;

  @override
  int get hashCode => Object.hash(opcode, rd, rn, operand2, setFlags);
}

/// Load from memory: `LDR Rd, [Rn]`.
final class Load extends ArmInstruction {
  const Load({required this.rd, required this.rn});

  /// Destination register.
  final int rd;

  /// Base address register.
  final int rn;

  @override
  bool operator ==(Object other) =>
      other is Load && other.rd == rd && other.rn == rn;

  @override
  int get hashCode => Object.hash(rd, rn);
}

/// Store to memory: `STR Rd, [Rn]`.
final class Store extends ArmInstruction {
  const Store({required this.rd, required this.rn});

  /// Source register.
  final int rd;

  /// Base address register.
  final int rn;

  @override
  bool operator ==(Object other) =>
      other is Store && other.rd == rd && other.rn == rn;

  @override
  int get hashCode => Object.hash(rd, rn);
}

/// No operation (encoded as `MOV R0, R0`).
final class Nop extends ArmInstruction {
  const Nop();

  @override
  bool operator ==(Object other) => other is Nop;

  @override
  int get hashCode => 0xE1A0;
}

/// A label (e.g. `loop:`): a named address, not an instruction.
final class Label extends ArmInstruction {
  const Label(this.name);

  /// The label name.
  final String name;

  @override
  bool operator ==(Object other) => other is Label && other.name == name;

  @override
  int get hashCode => name.hashCode;
}

/// The second operand of a data-processing instruction.
sealed class Operand2 {
  const Operand2();
}

/// A register operand (e.g. R1).
final class RegisterOperand extends Operand2 {
  const RegisterOperand(this.register);

  /// The register index.
  final int register;

  @override
  bool operator ==(Object other) =>
      other is RegisterOperand && other.register == register;

  @override
  int get hashCode => register.hashCode;
}

/// An immediate value (e.g. #42).
final class ImmediateOperand extends Operand2 {
  const ImmediateOperand(this.value);

  /// The immediate value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is ImmediateOperand && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

// ─── Errors ─────────────────────────────────────────────────────────────

/// An error that occurs during assembly.
sealed class AssemblerError implements Exception {
  const AssemblerError();
}

/// Unrecognized mnemonic.
final class UnknownMnemonic extends AssemblerError {
  const UnknownMnemonic(this.mnemonic);

  /// The mnemonic (uppercased, as the parser normalizes it).
  final String mnemonic;

  @override
  bool operator ==(Object other) =>
      other is UnknownMnemonic && other.mnemonic == mnemonic;

  @override
  int get hashCode => mnemonic.hashCode;

  @override
  String toString() => 'Unknown mnemonic: $mnemonic';
}

/// Invalid register name.
final class InvalidRegister extends AssemblerError {
  const InvalidRegister(this.register);

  /// The offending text.
  final String register;

  @override
  bool operator ==(Object other) =>
      other is InvalidRegister && other.register == register;

  @override
  int get hashCode => register.hashCode;

  @override
  String toString() => 'Invalid register: $register';
}

/// Invalid immediate value.
final class InvalidImmediate extends AssemblerError {
  const InvalidImmediate(this.value);

  /// The offending text.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is InvalidImmediate && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Invalid immediate: $value';
}

/// Wrong number of operands for the instruction.
final class InvalidOperandCount extends AssemblerError {
  const InvalidOperandCount({
    required this.mnemonic,
    required this.expected,
    required this.got,
  });

  /// The mnemonic (uppercased).
  final String mnemonic;

  /// How many operands were expected.
  final int expected;

  /// How many were found.
  final int got;

  @override
  bool operator ==(Object other) =>
      other is InvalidOperandCount &&
      other.mnemonic == mnemonic &&
      other.expected == expected &&
      other.got == got;

  @override
  int get hashCode => Object.hash(mnemonic, expected, got);

  @override
  String toString() => '$mnemonic: expected $expected operands, got $got';
}

/// General parse error.
final class ParseError extends AssemblerError {
  const ParseError(this.message);

  /// The detail message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is ParseError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'Parse error: $message';
}

// ─── Assembler ──────────────────────────────────────────────────────────

/// An ARM assembler: parses source text, encodes to 32-bit words.
class Assembler {
  /// Creates a new assembler with an empty label table.
  Assembler();

  /// Label-to-address mapping for branch resolution.
  ///
  /// Persists across [parse] calls (entries accumulate), like the
  /// reference.
  final Map<String, int> labels = {};

  /// Parses [source] into instructions (first pass).
  ///
  /// Strips comments and whitespace, records labels, and throws
  /// [AssemblerError] on invalid lines.
  List<ArmInstruction> parse(String source) {
    final instructions = <ArmInstruction>[];
    var address = 0;

    for (final rawLine in _lines(source)) {
      // Strip comments (everything after `;` or `//`).
      var line = rawLine;
      final semi = line.indexOf(';');
      if (semi >= 0) line = line.substring(0, semi);
      final slashes = line.indexOf('//');
      if (slashes >= 0) line = line.substring(0, slashes);
      line = _rustTrim(line);

      if (line.isEmpty) {
        continue;
      }

      // Labels: lines ending with `:`.
      if (line.endsWith(':')) {
        final label = _rustTrim(line.substring(0, line.length - 1));
        labels[label] = address;
        instructions.add(Label(label));
        continue;
      }

      final instr = _parseInstruction(line);
      // Labels don't count for address calculation.
      if (instr is! Label) {
        address += 1;
      }
      instructions.add(instr);
    }

    return instructions;
  }

  /// Splits [source] into lines like Rust `str::lines` (splits on
  /// `\n`, stripping one trailing `\r` per line).
  List<String> _lines(String source) {
    final lines = source.split('\n');
    // A trailing newline yields no extra line (the empty tail is
    // skipped as blank below, same as the reference).
    return [
      for (final line in lines)
        line.endsWith('\r') ? line.substring(0, line.length - 1) : line,
    ];
  }

  /// Parses a single instruction line.
  ArmInstruction _parseInstruction(String line) {
    // Split into mnemonic and operands at the first whitespace.
    final runes = line.runes.toList();
    var splitAt = runes.length;
    for (var i = 0; i < runes.length; i++) {
      if (_isRustWhitespace(runes[i])) {
        splitAt = i;
        break;
      }
    }
    final mnemonic =
        String.fromCharCodes(runes.sublist(0, splitAt)).toUpperCase();
    final operandsStr = splitAt < runes.length
        ? _rustTrim(String.fromCharCodes(runes.sublist(splitAt + 1)))
        : '';

    switch (mnemonic) {
      case 'NOP':
        return const Nop();
      case 'MOV':
      case 'MOVS':
        final operands = _splitOperands(operandsStr);
        if (operands.length != 2) {
          throw InvalidOperandCount(
              mnemonic: mnemonic, expected: 2, got: operands.length);
        }
        final rd = _parseRegister(operands[0]);
        if (rd == null) {
          throw InvalidRegister(operands[0]);
        }
        return DataProcessing(
          opcode: ArmOpcode.mov,
          rd: rd,
          rn: null,
          operand2: _parseOperand2(operands[1]),
          setFlags: mnemonic == 'MOVS',
        );
      case 'ADD':
      case 'ADDS':
      case 'SUB':
      case 'SUBS':
      case 'AND':
      case 'ANDS':
      case 'ORR':
      case 'ORRS':
      case 'EOR':
      case 'EORS':
      case 'RSB':
      case 'RSBS':
        var base = mnemonic;
        while (base.endsWith('S')) {
          base = base.substring(0, base.length - 1);
        }
        final setFlags = mnemonic.length > base.length;
        final opcode = _lookupOpcode(base);
        // Every arm mnemonic strips to a mapped base (ADD/SUB/AND/
        // ORR/EOR/RSB), so this is provably non-null -- the
        // reference's `ok_or_else` is dead for the same reason.
        // coverage:ignore-start
        if (opcode == null) {
          throw UnknownMnemonic(mnemonic);
        }
        // coverage:ignore-end
        final operands = _splitOperands(operandsStr);
        if (operands.length != 3) {
          throw InvalidOperandCount(
              mnemonic: mnemonic, expected: 3, got: operands.length);
        }
        final rd = _parseRegister(operands[0]);
        if (rd == null) {
          throw InvalidRegister(operands[0]);
        }
        final rn = _parseRegister(operands[1]);
        if (rn == null) {
          throw InvalidRegister(operands[1]);
        }
        return DataProcessing(
          opcode: opcode,
          rd: rd,
          rn: rn,
          operand2: _parseOperand2(operands[2]),
          setFlags: setFlags,
        );
      case 'CMP':
        final operands = _splitOperands(operandsStr);
        if (operands.length != 2) {
          throw InvalidOperandCount(
              mnemonic: mnemonic, expected: 2, got: operands.length);
        }
        final rn = _parseRegister(operands[0]);
        if (rn == null) {
          throw InvalidRegister(operands[0]);
        }
        return DataProcessing(
          opcode: ArmOpcode.cmp,
          rd: null,
          rn: rn,
          operand2: _parseOperand2(operands[1]),
          setFlags: true, // CMP always sets flags.
        );
      case 'LDR':
      case 'STR':
        final isLoad = mnemonic == 'LDR';
        final operands = _splitOperands(operandsStr);
        if (operands.length != 2) {
          throw InvalidOperandCount(
              mnemonic: mnemonic, expected: 2, got: operands.length);
        }
        final rd = _parseRegister(operands[0]);
        if (rd == null) {
          throw InvalidRegister(operands[0]);
        }
        // Parse [Rn] form (strips all brackets, like the reference).
        var base = operands[1];
        while (base.startsWith('[')) {
          base = base.substring(1);
        }
        while (base.endsWith(']')) {
          base = base.substring(0, base.length - 1);
        }
        base = _rustTrim(base);
        final rn = _parseRegister(base);
        if (rn == null) {
          throw InvalidRegister(base);
        }
        if (isLoad) {
          return Load(rd: rd, rn: rn);
        }
        return Store(rd: rd, rn: rn);
      default:
        throw UnknownMnemonic(mnemonic);
    }
  }

  /// Splits an operand string on commas (a plain split, like the
  /// reference implementation -- despite its docstring, brackets get
  /// no special treatment).
  List<String> _splitOperands(String s) {
    if (s.isEmpty) {
      return [];
    }
    return [for (final p in s.split(',')) _rustTrim(p)];
  }

  /// Parses an operand2 value (register or immediate).
  Operand2 _parseOperand2(String s) {
    final trimmed = _rustTrim(s);
    if (trimmed.startsWith('#')) {
      final val = _parseImmediate(trimmed);
      if (val == null) {
        throw InvalidImmediate(trimmed);
      }
      return ImmediateOperand(val);
    }
    final reg = _parseRegister(trimmed);
    if (reg != null) {
      return RegisterOperand(reg);
    }
    throw ParseError('Cannot parse operand: $trimmed');
  }

  /// Encodes parsed [instructions] into 32-bit words (second pass).
  ///
  /// Labels produce no output. This never throws: every parsed shape
  /// has an encoding (the reference returns `Result` but has no error
  /// path either).
  List<int> encode(List<ArmInstruction> instructions) {
    final binary = <int>[];

    for (final instr in instructions) {
      switch (instr) {
        case Label():
          break; // Labels don't produce binary output.
        case Nop():
          // NOP is encoded as MOV R0, R0 (standard ARM NOP).
          binary.add(0xE1A00000);
        case DataProcessing(
            :final opcode,
            :final rd,
            :final rn,
            :final operand2,
            :final setFlags
          ):
          const cond = 0xE; // Always execute.
          final rdVal = rd ?? 0;
          final rnVal = rn ?? 0;
          final sBit = setFlags ? 1 : 0;
          final opcodeVal = opcode.value;
          final int iBit;
          final int op2Val;
          switch (operand2) {
            case ImmediateOperand(:final value):
              iBit = 1;
              op2Val = value & 0xFFF;
            case RegisterOperand(:final register):
              iBit = 0;
              op2Val = register & 0xF;
          }
          // [31-28: cond] [27-26: 00] [25: I] [24-21: opcode]
          // [20: S] [19-16: Rn] [15-12: Rd] [11-0: operand2]
          final word = (cond << 28) |
              (iBit << 25) |
              (opcodeVal << 21) |
              (sBit << 20) |
              (rnVal << 16) |
              (rdVal << 12) |
              op2Val;
          binary.add(word);
        case Load(:final rd, :final rn):
          // LDR: cond=AL, bits 27-26=01, load bit set, offset=0.
          final word = 0xE5900000 | (rn << 16) | (rd << 12);
          binary.add(word);
        case Store(:final rd, :final rn):
          // STR: same as LDR with the load bit clear.
          final word = 0xE5800000 | (rn << 16) | (rd << 12);
          binary.add(word);
      }
    }

    return binary;
  }
}
