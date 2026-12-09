/// Pure Intel 8008 instruction encoder.
///
/// The Dart lane of the Rust `intel8008-encoder` crate: opcodes,
/// capacity constants, and the `MVI A` / `JMP` / `CAL` helpers.
/// No IR knowledge; consumed by the backend.
library;

/// `HLT` — halt the CPU. Bit pattern: `01_110_110`.
const int hlt = 0x76;

/// `RET` — return from subroutine (unconditional, encoded as
/// `00 000 111`). Used for non-entry-function returns; the entry
/// function emits `HLT` instead.
const int ret = 0x07;

/// `MVI A, n` — load 8-bit immediate into accumulator (register A).
/// 2-byte instruction: `0x3E nn`.
const int mviA = 0x3E;

/// `JMP addr` — unconditional jump to a 14-bit address. 3-byte
/// instruction (`0x44` is JFC, NOT JMP — bit-2/3 family hazard).
const int jmp = 0x7C;

/// `CAL addr` — call subroutine at 14-bit address. 3-byte
/// instruction. Pairs with `RET` for function returns.
const int cal = 0x7E;

/// Number of 7 GP registers (A, B, C, D, E, H, L). The 8008 has
/// no fully general r0..r15 — these are named registers in the
/// AAPCS-like ABI the LANG VM uses.
const int gpRegisterCount = 7;

/// Maximum unsigned 8-bit `MVI A` immediate (= 255).
const int mviMax = 255;

/// Encode `MVI A, n` as a 2-byte instruction: `[0x3E, n]`.
///
/// `n` is masked to 8 bits: the reference takes a `u8`, so values
/// above 255 are unrepresentable there, and the mask enforces the
/// same boundary here, keeping the function total.
List<int> encodeMviA(int n) => [mviA, n & 0xFF];

/// Encode `JMP addr` as a 3-byte instruction. The 14-bit address
/// is encoded as low byte first, then the high 6 bits.
List<int> encodeJmp(int addr) {
  final masked = addr & 0x3FFF;
  return [jmp, masked & 0xFF, (masked >> 8) & 0x3F];
}

/// Encode `CAL addr` as a 3-byte instruction (same address shape
/// as JMP).
List<int> encodeCal(int addr) {
  final masked = addr & 0x3FFF;
  return [cal, masked & 0xFF, (masked >> 8) & 0x3F];
}
