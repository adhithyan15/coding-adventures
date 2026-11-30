/// Every error this crate can produce, carrying a byte offset into the
/// source for error messages. Distinct from the binary parser's error
/// on purpose — a harness grading `assert_malformed` needs to tell
/// "our text parser rejected this" apart from "our binary parser
/// rejected this."
library;

/// Quote [s] the way Rust's `{:?}` debug format quotes a string:
/// double quotes, with backslash, quote, newline, carriage-return,
/// tab, and other C0/DEL code points escaped.
String _debugQuote(String s) {
  final buf = StringBuffer('"');
  for (final rune in s.runes) {
    switch (rune) {
      case 0x5C:
        buf.write(r'\\');
      case 0x22:
        buf.write(r'\"');
      case 0x0A:
        buf.write(r'\n');
      case 0x0D:
        buf.write(r'\r');
      case 0x09:
        buf.write(r'\t');
      default:
        if (rune < 0x20 || rune == 0x7F) {
          buf.write('\\u{${rune.toRadixString(16)}}');
        } else {
          buf.writeCharCode(rune);
        }
    }
  }
  buf.write('"');
  return buf.toString();
}

String _hexByte(int byte) =>
    '0x${byte.toRadixString(16).padLeft(2, '0')}';

sealed class WastParseError implements Exception {
  const WastParseError();

  String get message;

  @override
  String toString() => message;
}

final class UnterminatedBlockComment extends WastParseError {
  const UnterminatedBlockComment(this.pos);

  final int pos;

  @override
  String get message => 'unterminated block comment starting at byte $pos';

  @override
  bool operator ==(Object other) =>
      other is UnterminatedBlockComment && other.pos == pos;

  @override
  int get hashCode => pos;
}

final class UnterminatedString extends WastParseError {
  const UnterminatedString(this.pos);

  final int pos;

  @override
  String get message => 'unterminated string literal starting at byte $pos';

  @override
  bool operator ==(Object other) =>
      other is UnterminatedString && other.pos == pos;

  @override
  int get hashCode => pos;
}

final class InvalidEscape extends WastParseError {
  const InvalidEscape(this.pos);

  final int pos;

  @override
  String get message => 'invalid string escape at byte $pos';

  @override
  bool operator ==(Object other) =>
      other is InvalidEscape && other.pos == pos;

  @override
  int get hashCode => pos;
}

final class InvalidUtf8 extends WastParseError {
  const InvalidUtf8(this.pos);

  final int pos;

  @override
  String get message => 'invalid UTF-8 at byte $pos';

  @override
  bool operator ==(Object other) =>
      other is InvalidUtf8 && other.pos == pos;

  @override
  int get hashCode => pos;
}

final class UnexpectedByte extends WastParseError {
  const UnexpectedByte(this.pos, this.byte);

  final int pos;
  final int byte;

  @override
  String get message => 'unexpected byte ${_hexByte(byte)} at offset $pos';

  @override
  bool operator ==(Object other) =>
      other is UnexpectedByte && other.pos == pos && other.byte == byte;

  @override
  int get hashCode => Object.hash(pos, byte);
}

final class UnexpectedEof extends WastParseError {
  const UnexpectedEof();

  @override
  String get message => 'unexpected end of input';

  @override
  bool operator ==(Object other) => other is UnexpectedEof;

  @override
  int get hashCode => 0;
}

final class UnexpectedToken extends WastParseError {
  const UnexpectedToken(this.pos, this.found, this.expected);

  final int pos;
  final String found;
  final String expected;

  @override
  String get message =>
      'at byte $pos: expected $expected, found ${_debugQuote(found)}';

  @override
  bool operator ==(Object other) =>
      other is UnexpectedToken &&
      other.pos == pos &&
      other.found == found &&
      other.expected == expected;

  @override
  int get hashCode => Object.hash(pos, found, expected);
}

final class UnknownInstruction extends WastParseError {
  const UnknownInstruction(this.pos, this.name);

  final int pos;
  final String name;

  @override
  String get message => 'at byte $pos: unknown instruction ${_debugQuote(name)}';

  @override
  bool operator ==(Object other) =>
      other is UnknownInstruction && other.pos == pos && other.name == name;

  @override
  int get hashCode => Object.hash(pos, name);
}

final class UnknownIdentifier extends WastParseError {
  const UnknownIdentifier(this.pos, this.name, this.space);

  final int pos;
  final String name;
  final String space;

  @override
  String get message =>
      'at byte $pos: unknown $space identifier ${_debugQuote(name)}';

  @override
  bool operator ==(Object other) =>
      other is UnknownIdentifier &&
      other.pos == pos &&
      other.name == name &&
      other.space == space;

  @override
  int get hashCode => Object.hash(pos, name, space);
}

final class DuplicateIdentifier extends WastParseError {
  const DuplicateIdentifier(this.pos, this.name, this.space);

  final int pos;
  final String name;
  final String space;

  @override
  String get message =>
      'at byte $pos: duplicate $space identifier ${_debugQuote(name)}';

  @override
  bool operator ==(Object other) =>
      other is DuplicateIdentifier &&
      other.pos == pos &&
      other.name == name &&
      other.space == space;

  @override
  int get hashCode => Object.hash(pos, name, space);
}

final class InvalidNumericLiteral extends WastParseError {
  const InvalidNumericLiteral(this.pos, this.text);

  final int pos;
  final String text;

  @override
  String get message =>
      'at byte $pos: invalid numeric literal ${_debugQuote(text)}';

  @override
  bool operator ==(Object other) =>
      other is InvalidNumericLiteral &&
      other.pos == pos &&
      other.text == text;

  @override
  int get hashCode => Object.hash(pos, text);
}

final class InvalidNumericLiteralForType extends WastParseError {
  const InvalidNumericLiteralForType(this.pos, this.text, this.ty);

  final int pos;
  final String text;
  final String ty;

  @override
  String get message =>
      'at byte $pos: ${_debugQuote(text)} is not a valid $ty literal';

  @override
  bool operator ==(Object other) =>
      other is InvalidNumericLiteralForType &&
      other.pos == pos &&
      other.text == text &&
      other.ty == ty;

  @override
  int get hashCode => Object.hash(pos, text, ty);
}

/// Nested `(...)` forms deeper than sexpr.dart's `maxNestingDepth` —
/// a clean, catchable error instead of a hard stack overflow on
/// adversarially deep input like `((((((...))))))`.
final class TooDeeplyNested extends WastParseError {
  const TooDeeplyNested(this.pos);

  final int pos;

  @override
  String get message =>
      'at byte $pos: nesting depth exceeds the parser\'s limit';

  @override
  bool operator ==(Object other) =>
      other is TooDeeplyNested && other.pos == pos;

  @override
  int get hashCode => pos;
}

/// A `func` gives BOTH an explicit `(type $sig)` reference AND its own
/// literal `(param ...)` forms, and the two disagree in arity. Rejecting
/// the mismatch here, at parse time, is both the spec-correct behavior
/// and the fix that keeps every later local-index computation sound by
/// construction.
final class TypeUseParamCountMismatch extends WastParseError {
  const TypeUseParamCountMismatch(this.pos, this.declared, this.referenced);

  final int pos;
  final int declared;
  final int referenced;

  @override
  String get message =>
      'at byte $pos: func declares $declared param(s) inline but its '
      '(type ...) reference has $referenced';

  @override
  bool operator ==(Object other) =>
      other is TypeUseParamCountMismatch &&
      other.pos == pos &&
      other.declared == declared &&
      other.referenced == referenced;

  @override
  int get hashCode => Object.hash(pos, declared, referenced);
}

/// A `(module binary "...")` **directive** (not `assert_malformed`'s
/// deliberately-broken bytes, which stay raw and are graded, never
/// routed through this error) failed to decode as a real `.wasm`
/// binary via the binary module parser.
final class EmbeddedBinaryModuleError extends WastParseError {
  const EmbeddedBinaryModuleError(this.pos, this.messageSuffix);

  final int pos;
  final String messageSuffix;

  @override
  String get message =>
      'at byte $pos: embedded (module binary ...) failed to decode: $messageSuffix';

  @override
  bool operator ==(Object other) =>
      other is EmbeddedBinaryModuleError &&
      other.pos == pos &&
      other.messageSuffix == messageSuffix;

  @override
  int get hashCode => Object.hash(pos, messageSuffix);
}

/// A `(@...)` **annotation** form whose id is empty: bare `(@)`,
/// `(@ )`, `(@ x)` (whitespace between `@` and what should be the id
/// text), or `(@"")` (an adjacent but empty quoted id). Per the real
/// spec grammar, the id must immediately follow `@` with no
/// intervening whitespace, and must be non-empty.
final class EmptyAnnotationId extends WastParseError {
  const EmptyAnnotationId(this.pos);

  final int pos;

  @override
  String get message => 'at byte $pos: empty annotation id';

  @override
  bool operator ==(Object other) =>
      other is EmptyAnnotationId && other.pos == pos;

  @override
  int get hashCode => pos;
}

/// A raw (unescaped) control character or DEL appeared literally
/// inside a `"..."` string literal. Only bytes the tokenizer sees
/// OUTSIDE of any `\`-escape trigger this; `"\00"`/`"\0a"` (the
/// hex-byte escape) are unaffected.
final class IllegalStringCharacter extends WastParseError {
  const IllegalStringCharacter(this.pos, this.byte);

  final int pos;
  final int byte;

  @override
  String get message =>
      'at byte $pos: illegal unescaped character ${_hexByte(byte)} inside a string literal';

  @override
  bool operator ==(Object other) =>
      other is IllegalStringCharacter &&
      other.pos == pos &&
      other.byte == byte;

  @override
  int get hashCode => Object.hash(pos, byte);
}

/// A memory instruction's `align=N` immediate whose `N` is not a power
/// of two (including `N = 0`). A text-format syntax rule caught at
/// parse time.
final class InvalidAlignment extends WastParseError {
  const InvalidAlignment(this.pos, this.value);

  final int pos;
  final int value;

  @override
  String get message =>
      'at byte $pos: alignment $value must be a power of two';

  @override
  bool operator ==(Object other) =>
      other is InvalidAlignment && other.pos == pos && other.value == value;

  @override
  int get hashCode => Object.hash(pos, value);
}
