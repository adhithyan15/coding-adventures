// SPDX-License-Identifier: Apache-2.0
//
// Pure GE-225 instruction encoder: the encoding tables
// (opcode constants and `encode_*` helpers) and nothing
// else. Each 20-bit instruction word is emitted as 3 bytes,
// big-endian, with the top 4 bits of byte 0 always zero.

import 'dart:typed_data';

/// `LDA` (load accumulator with 16-bit immediate) opcode nibble.
const int ldaOpcodeNibble = 0x1;

/// `STA` (exchange-with-ACC on this skeleton) opcode nibble.
const int staOpcodeNibble = 0x2;

/// `LD` (copy register into ACC) opcode nibble.
const int ldOpcodeNibble = 0x3;

/// `ADD` opcode nibble. `ACC <- ACC + r`.
const int addOpcodeNibble = 0x4;

/// `SUB` opcode nibble. `ACC <- ACC - r`.
const int subOpcodeNibble = 0x5;

/// `BR` (unconditional branch) opcode nibble.
const int brOpcodeNibble = 0x6;

/// `BNZ` (branch if non-zero) opcode nibble.
const int bnzOpcodeNibble = 0x7;

/// `BZ` (branch if zero) opcode nibble.
const int bzOpcodeNibble = 0x8;

/// `JSR` (jump subroutine) opcode nibble.
const int jsrOpcodeNibble = 0x9;

/// `RTS` (return from subroutine) opcode nibble.
const int rtsOpcodeNibble = 0xa;

/// `BMI` (branch if minus / ACC sign bit set) opcode nibble.
const int bmiOpcodeNibble = 0xb;

/// Canonical 3-byte `HLT` word (= all zeros). A fresh copy per
/// access, matching the reference value semantics.
Uint8List get haltWord => Uint8List.fromList([0x00, 0x00, 0x00]);

/// Canonical 3-byte `RTS` word. A fresh copy per access,
/// matching the reference value semantics.
Uint8List get rtsWord => Uint8List.fromList([rtsOpcodeNibble, 0x00, 0x00]);

/// Number of GP registers (`r0..r15`).
const int gpRegisterCount = 16;

/// Largest signed 16-bit immediate `LDA n` can carry (`32767`).
const int ldaMaxSigned = 32767;

/// Smallest signed 16-bit immediate `LDA n` can carry (`-32768`).
const int ldaMinSigned = -32768;

/// Largest unsigned 16-bit immediate `LDA n` can carry (`65535`).
/// Values in `[32768, 65535]` are accepted via two's-complement
/// reinterpretation.
const int ldaMaxUnsigned = 65535;

/// Encode `LDA imm16` as 3 bytes, big-endian.
///
/// The caller fits the value into 16 bits (see [ldaMinSigned]
/// / [ldaMaxUnsigned]); out-of-range inputs throw
/// [ArgumentError], since the reference `u16` parameter cannot
/// express them.
Uint8List encodeLda(int imm16) {
  _checkU16(imm16, 'imm16');
  return Uint8List.fromList([
    ldaOpcodeNibble,
    (imm16 >> 8) & 0xff,
    imm16 & 0xff,
  ]);
}

/// Encode `STA r` as 3 bytes. `r` is masked to 4 bits: `(r &
/// 0xFF) & 0x0F` equals `r & 0x0F` for every integer, so the
/// mask is the unique bitwise-consistent total extension of
/// the reference masking.
Uint8List encodeSta(int r) =>
    Uint8List.fromList([staOpcodeNibble, 0x00, r & 0x0f]);

/// Encode `LD r` as 3 bytes. `r` is masked to 4 bits (see
/// [encodeSta] for why the mask extends to every integer).
Uint8List encodeLd(int r) =>
    Uint8List.fromList([ldOpcodeNibble, 0x00, r & 0x0f]);

/// Encode `ADD r` as 3 bytes. `r` is masked to 4 bits (see
/// [encodeSta] for why the mask extends to every integer).
Uint8List encodeAdd(int r) =>
    Uint8List.fromList([addOpcodeNibble, 0x00, r & 0x0f]);

/// Encode `SUB r` as 3 bytes. `r` is masked to 4 bits (see
/// [encodeSta] for why the mask extends to every integer).
Uint8List encodeSub(int r) =>
    Uint8List.fromList([subOpcodeNibble, 0x00, r & 0x0f]);

/// Encode `BR addr` (unconditional branch) as 3 bytes,
/// big-endian 16-bit byte address.
Uint8List encodeBr(int addr) => _encodeBranch(brOpcodeNibble, addr);

/// Encode `BNZ addr` (branch if non-zero).
Uint8List encodeBnz(int addr) => _encodeBranch(bnzOpcodeNibble, addr);

/// Encode `BZ addr` (branch if zero).
Uint8List encodeBz(int addr) => _encodeBranch(bzOpcodeNibble, addr);

/// Encode `BMI addr` (branch if ACC sign bit set).
Uint8List encodeBmi(int addr) => _encodeBranch(bmiOpcodeNibble, addr);

/// Encode `JSR addr` (push PC+3 and branch).
Uint8List encodeJsr(int addr) => _encodeBranch(jsrOpcodeNibble, addr);

/// Shared big-endian-address encoder used by `BR` / `BNZ` /
/// `BZ` / `BMI` / `JSR`. Out-of-range addresses throw
/// [ArgumentError], since the reference `u16` parameter cannot
/// express them.
Uint8List _encodeBranch(int opcodeNibble, int addr) {
  _checkU16(addr, 'addr');
  return Uint8List.fromList([
    opcodeNibble,
    (addr >> 8) & 0xff,
    addr & 0xff,
  ]);
}

void _checkU16(int value, String name) {
  if (value < 0 || value > 0xffff) {
    throw ArgumentError.value(value, name, 'must fit in 16 bits');
  }
}

/// Decode a 3-byte big-endian word into its opcode nibble and
/// address-or-immediate low 16 bits. Strips the top 4 bits of
/// byte 0 (which are always zero on this skeleton).
///
/// Words of any other length throw [ArgumentError], since the
/// reference `[u8; 3]` parameter cannot express them.
({int opcode, int payload}) decodeWord(Uint8List word) {
  if (word.length != 3) {
    throw ArgumentError.value(word, 'word', 'must hold exactly 3 bytes');
  }
  final opcode = word[0] & 0x0f;
  final payload = (word[1] << 8) | word[2];
  return (opcode: opcode, payload: payload);
}
