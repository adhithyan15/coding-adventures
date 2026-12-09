/// Canonical IBM 704 instruction-word encoder and transport.
///
/// The Dart lane of the Rust `ibm704-encoder` crate. The 704 uses
/// 36-bit words and IBM's left-to-right bit numbering (`S`, then
/// 1 through 35). This library constructs the historical Type A
/// and Type B layouts and transports every word as five
/// big-endian bytes with a reserved zero high nibble.
///
/// Dart has no octal literals; every octal constant below carries
/// its reference spelling in a comment.
library;

import 'dart:typed_data';

/// `HTR Y` — Halt and Transfer (`+0000`). Reference: `0o000`.
const int htr = 0x000;

/// `HPR Y` — Halt and Proceed (`+0420`). Reference: `0o420`.
const int hpr = 0x110;

/// `CLA Y` — Clear and Add (`+0500`). Reference: `0o500`.
const int cla = 0x140;

/// Number of bits in one IBM 704 word.
const int wordBits = 36;

/// Mask covering exactly one IBM 704 word.
const int wordMask = 0xFFFFFFFFF;

/// Number of transport bytes per word.
const int bytesPerWord = 5;

/// Width of an address or decrement field.
const int addrBits = 15;

/// Mask covering an address or decrement field.
const int addrMask = 0x7FFF;

/// Mask covering the nine-bit Type B operation magnitude.
/// Reference: `0o777`.
const int opcodeMask = 0x1FF;

/// Mask covering the three-bit tag field.
const int tagMask = 0x7;

/// Raw bit position of the Type B operation magnitude.
const int opcodeShift = 24;

/// Raw bit position of the Type A decrement field.
const int decrementShift = 18;

/// Raw bit position of the tag field in both instruction types.
const int tagShift = 15;

/// Raw sign-bit mask (IBM position `S`).
const int signBit = 0x800000000;

/// Canonical `HTR 0` transport bytes (= `packWord(encodeHtr(0))`).
const List<int> htrHaltBytes = [0, 0, 0, 0, 0];

/// A Type A prefix failure: the prefix must fit in three bits
/// and have IBM bits 1–2 non-zero.
final class InvalidTypeAPrefix implements Exception {
  const InvalidTypeAPrefix(this.prefix);

  final int prefix;

  @override
  bool operator ==(Object other) =>
      other is InvalidTypeAPrefix && other.prefix == prefix;

  @override
  int get hashCode => prefix.hashCode;

  @override
  String toString() =>
      'IBM 704 Type A prefix must fit in three bits and have its '
      'low two bits non-zero, got 0b${prefix.toRadixString(2).padLeft(3, '0')}';
}

/// A transport-length failure: streams must hold complete words.
final class InvalidLength implements Exception {
  const InvalidLength(this.length);

  final int length;

  @override
  bool operator ==(Object other) =>
      other is InvalidLength && other.length == length;

  @override
  int get hashCode => length.hashCode;

  @override
  String toString() =>
      'IBM 704 byte stream length must be a multiple of $bytesPerWord, '
      'got $length';
}

/// A reserved-nibble failure: the first byte's high nibble must be zero.
final class ReservedNibble implements Exception {
  const ReservedNibble(this.byte);

  final int byte;

  @override
  bool operator ==(Object other) =>
      other is ReservedNibble && other.byte == byte;

  @override
  int get hashCode => byte.hashCode;

  @override
  String toString() =>
      'IBM 704 word has non-zero reserved high nibble in first byte '
      '0x${byte.toRadixString(16).padLeft(2, '0').toUpperCase()}';
}

/// Encode a historical Type B instruction.
///
/// Raw layout: sign at bit 35, two required zero bits, nine-bit
/// operation at bits 32–24, six unused zero bits, tag at bits
/// 17–15, address at bits 14–0. Out-of-range operands are masked
/// exactly like the reference.
int encodeTypeB(bool negative, int opcode, int tag, int address) {
  final sign = negative ? signBit : 0;
  return sign |
      (((opcode & opcodeMask) << opcodeShift) |
          ((tag & tagMask) << tagShift) |
          (address & addrMask));
}

/// Encode a historical Type A instruction.
///
/// The prefix is IBM bits `S,1,2`; the decrement, tag, and address
/// fields occupy the remaining 33 bits. Prefixes wider than three
/// bits, or whose IBM bits 1–2 are both zero, throw
/// [InvalidTypeAPrefix] because those words are architecturally
/// Type B. A negative prefix (unrepresentable as `u8`) is an
/// [ArgumentError]: the error message renders the rejected byte
/// in binary, which has no defined spelling for negatives.
int encodeTypeA(int prefix, int decrement, int tag, int address) {
  if (prefix < 0) {
    throw ArgumentError.value(prefix, 'prefix', 'must be a u8 (0..255)');
  }
  if (prefix > tagMask || prefix & 0x3 == 0) {
    throw InvalidTypeAPrefix(prefix);
  }
  return ((prefix << 33) |
      (((decrement & addrMask) << decrementShift) |
          ((tag & tagMask) << tagShift) |
          (address & addrMask)));
}

/// Encode a positive, untagged Type B instruction.
int encodeInstruction(int opcode, int address) =>
    encodeTypeB(false, opcode, 0, address);

/// Encode `HTR Y`.
int encodeHtr(int address) => encodeInstruction(htr, address);

/// Encode `HPR Y`.
int encodeHpr(int address) => encodeInstruction(hpr, address);

/// Encode `CLA Y`.
int encodeCla(int address) => encodeInstruction(cla, address);

/// Pack a 36-bit word into the canonical five-byte big-endian
/// transport. Wider inputs are masked to 36 bits, exactly like
/// the reference (which also makes negative Dart ints total:
/// `&` keeps their low 36 bits).
List<int> packWord(int word) {
  final masked = word & wordMask;
  return [
    (masked >> 32) & 0x0F,
    (masked >> 24) & 0xFF,
    (masked >> 16) & 0xFF,
    (masked >> 8) & 0xFF,
    masked & 0xFF,
  ];
}

/// Decode one canonical five-byte word.
///
/// Throws [ArgumentError] when [bytes] does not hold exactly
/// five bytes (the reference's `[u8; 5]` type guarantees this
/// statically).
int unpackWord(Uint8List bytes) {
  if (bytes.length != bytesPerWord) {
    throw ArgumentError.value(
        bytes, 'bytes', 'must hold exactly $bytesPerWord bytes');
  }
  if (bytes[0] & 0xF0 != 0) {
    throw ReservedNibble(bytes[0]);
  }
  return ((bytes[0] << 32) |
      (bytes[1] << 24) |
      (bytes[2] << 16) |
      (bytes[3] << 8) |
      bytes[4]);
}

/// Decode a stream of canonical five-byte words.
///
/// The first failing word wins, exactly like the reference's
/// short-circuiting collect.
List<int> unpackWords(Uint8List program) {
  if (program.length % bytesPerWord != 0) {
    throw InvalidLength(program.length);
  }
  final words = <int>[];
  for (var i = 0; i < program.length; i += bytesPerWord) {
    words.add(unpackWord(Uint8List.view(
        program.buffer, program.offsetInBytes + i, bytesPerWord)));
  }
  return words;
}
