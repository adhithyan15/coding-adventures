/// Pure ARMv7-A (A32) instruction encoder.
///
/// The Dart lane of the Rust `armv7-encoder` crate: encoding base
/// constants, canonical words, and the `MOV` helpers. No IR
/// knowledge; consumed by the backend.
library;

/// ARMv7-A `BX LR` (branch and exchange to link register) — the
/// AAPCS32 return-from-function instruction.
const int bxLr = 0xE12FFF1E;

/// ARMv7-A `BKPT #0` — breakpoint trap, halts an emulator's
/// single-stepper. Used as a HLT-equivalent in emit-only contexts.
const int bkpt = 0xE12FFF7F;

/// Base encoding for `MOV Rd, #imm8` with `Rd = r0`. OR in
/// `(rd << 12) | imm8` to specialise.
const int movImmR0Base = 0xE3A00000;

/// Base encoding for `MOV Rd, Rm` (register-to-register). OR in
/// `(Rd << 12) | Rm`.
const int movRegBase = 0xE1A00000;

/// Number of GP registers in the ABI scratch + saved set we
/// allocate from — 12 (`r0..r11`). `r12 (ip)`, `r13 (sp)`,
/// `r14 (lr)`, `r15 (pc)` are reserved by the ABI.
const int gpRegisterCount = 12;

/// Maximum 8-bit immediate `MOV` can carry directly (= 255).
/// Wider values require `movw`/`movt` pairs or rotated immediates,
/// neither of which v0.1.0 of `armv7-backend` supports.
const int movImmMax = 255;

/// Encode `MOV Rd, #imm8` — 8-bit immediate move.
///
/// `rd` is masked to 4 bits, exactly like the reference. `imm8`
/// is masked to 8 bits: the reference takes a `u8`, so values
/// above 255 are unrepresentable there, and the mask enforces the
/// same boundary here (the backend range-checks at lowering time).
int encodeMovImm(int rd, int imm8) =>
    movImmR0Base | (((rd & 0x0F) << 12) | (imm8 & 0xFF));

/// Encode `MOV Rd, Rm` — register-to-register copy.
///
/// Both indices are masked to 4 bits, exactly like the reference.
int encodeMovReg(int rd, int rm) =>
    movRegBase | (((rd & 0x0F) << 12) | (rm & 0x0F));
