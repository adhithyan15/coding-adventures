/// Pure Intel 4004 instruction encoder.
///
/// The Dart lane of the Rust `intel4004-encoder` crate: opcode
/// constants for register, RAM-address, and RAM-data operations,
/// the canonical halt-loop word, capacity constants, and one
/// `encode_*` helper per opcode family. No IR knowledge;
/// consumed by the backend.
library;

/// `LDM n` — load 4-bit immediate into ACC. High nibble. Form:
/// `0xD0 | (n & 0x0F)`.
const int ldmOpcode = 0xD0;

/// `LD r` — copy register `r` into ACC. High nibble. Form:
/// `0xA0 | (r & 0x0F)`.
const int ldOpcode = 0xA0;

/// `XCH r` — exchange register `r` with ACC. High nibble. Form:
/// `0xB0 | (r & 0x0F)`. This is the 4004's STORE-equivalent —
/// it's the only way to put ACC's contents into a GP register.
const int xchOpcode = 0xB0;

/// `JUN` high nibble — unconditional jump to a 12-bit ROM address.
/// 2-byte instruction: `0100 aaaa aaaaaaaa`.
const int junOpcode = 0x40;

/// `FIM Pp, data` — fetch an 8-bit immediate into register pair `p`.
const int fimOpcode = 0x20;

/// `WRM` — write ACC to the selected RAM character.
const int wrmOpcode = 0xE0;

/// `RDM` — read the selected RAM character into ACC.
const int rdmOpcode = 0xE9;

/// `WR0` base opcode — write ACC to one of four RAM status characters.
const int wrStatusOpcode = 0xE4;

/// `RD0` base opcode — read one of four RAM status characters into ACC.
const int rdStatusOpcode = 0xEC;

/// `DCL` — select the RAM bank named by ACC.
const int dclOpcode = 0xFD;

/// Canonical 2-byte "halt loop" — `JUN 0x000`.
///
/// The 4004 has no formal `HLT`. Emitted at ROM address 0, this
/// 2-byte instruction unconditionally jumps to address 0 — itself
/// — looping forever.
const List<int> haltLoop = [junOpcode, 0x00];

/// Number of GP registers — 16 (`r0..r15`).
const int gpRegisterCount = 16;

/// Maximum unsigned 4-bit immediate `LDM` can carry (= 15).
const int ldmMax = 15;

/// Minimum signed 4-bit immediate `LDM` can carry (= -8 via two's
/// complement reinterpretation).
const int ldmMinSigned = -8;

/// Encode `LDM n` as a single byte. The 4-bit immediate `n` is
/// masked into the low nibble.
int encodeLdm(int n) => ldmOpcode | (n & 0x0F);

/// Encode `LD r` as a single byte. The 4-bit register index is
/// masked into the low nibble.
int encodeLd(int r) => ldOpcode | (r & 0x0F);

/// Encode `XCH r` as a single byte.
int encodeXch(int r) => xchOpcode | (r & 0x0F);

/// Encode `JUN addr` as 2 bytes — high nibble + 12-bit address.
///
/// `addr` is masked to 12 bits (`0x0FFF`).
List<int> encodeJun(int addr) {
  final masked = addr & 0x0FFF;
  return [junOpcode | ((masked >> 8) & 0x0F), masked & 0xFF];
}

/// Encode `FIM Pp, data` as two bytes.
///
/// `data` is masked to 8 bits: the reference takes a `u8`, so
/// wider values are unrepresentable there, and the mask enforces
/// the same boundary here, keeping the function total.
List<int> encodeFim(int pair, int data) =>
    [fimOpcode | ((pair & 0x07) << 1), data & 0xFF];

/// Encode `SRC Pp`, which selects the RAM register and character
/// held in pair `p`.
int encodeSrc(int pair) => fimOpcode | ((pair & 0x07) << 1) | 1;

/// Encode `WRM`.
int encodeWrm() => wrmOpcode;

/// Encode `RDM`.
int encodeRdm() => rdmOpcode;

/// Encode `WR0` through `WR3`.
int encodeWrStatus(int index) => wrStatusOpcode | (index & 0x03);

/// Encode `RD0` through `RD3`.
int encodeRdStatus(int index) => rdStatusOpcode | (index & 0x03);

/// Encode `DCL`.
int encodeDcl() => dclOpcode;
