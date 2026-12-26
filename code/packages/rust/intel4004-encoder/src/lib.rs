//! # `intel4004-encoder` — pure Intel 4004 instruction encoder.
//!
//! Mirror of [`ge225-encoder`] / [`aarch64-encoder`] for the Intel
//! 4004, the **world's first commercial microprocessor** (1971).
//!
//! ## What's in it
//!
//! - Opcode constants for register, RAM-address, and RAM-data operations.
//! - The repository's halt opcode (`HLT_OPCODE = 0x01`), and the word
//!   `HALT_LOOP = [0x40, 0x00]` (`JUN 0x000`).
//! - Capacity constants (`GP_REGISTER_COUNT`, `LDM_MAX`).
//! - `encode_*` helpers — one per opcode family.
//!
//! No IR knowledge.  No `jit-core` dependency.  Consumed by
//! `intel4004-backend` (Phase 4 of the historical-arch backend
//! migration).  The deprecated `iir-to-intel4004` re-export was
//! removed once the migration completed.
//!
//! ## Background on the architectural correction
//!
//! See [`HISTORICAL-ARCH-BACKEND-MIGRATION.md`](../../../specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md).
//!
//! ## ISA quick reference (subset used here)
//!
//! | Mnemonic | Opcode | Bytes | Effect |
//! |----------|--------|-------|--------|
//! | `LDM n`  | `1101 nnnn` (`0xD0 \| n`) | 1 | ACC ← 4-bit immediate `n` |
//! | `LD r`   | `1010 rrrr` (`0xA0 \| r`) | 1 | ACC ← register `r` |
//! | `ADD r`  | `1000 rrrr` (`0x80 \| r`) | 1 | ACC ← ACC + register `r` + carry-in |
//! | `XCH r`  | `1011 rrrr` (`0xB0 \| r`) | 1 | ACC ↔ register `r` |
//! | `CLC`    | `1111 0001` (`0xF1`) | 1 | carry ← 0 |
//! | `JUN a`  | `0100 aaaa aaaaaaaa` | 2 | unconditional jump to 12-bit ROM addr |
//! | `HLT`    | `0000 0001` (`0x01`) | 1 | stop (repository simulators only) |
//!
//! ## Halting
//!
//! The real 4004 has **no HLT**.  The repository's simulators (behavioural
//! and gate-level) add one at the unused opcode `0x01` (spec 07d), and it is
//! what compiled programs use to stop.  Real silicon does not stop there.
//!
//! `JUN 0x000` is *not* a halt.  It is a self-loop only when it sits at ROM
//! address 0; after any other code it restarts the program, repeating every
//! RAM write (#23041).
//!
//! ## Quick start
//!
//! ```
//! use intel4004_encoder::{encode_add, encode_clc, encode_hlt, encode_ldm, encode_xch};
//!
//! // LDM 5 = 0xD5
//! assert_eq!(encode_ldm(5), 0xD5);
//!
//! // XCH r3 = 0xB3
//! assert_eq!(encode_xch(3), 0xB3);
//!
//! // ADD r3 = 0x83; clear carry before an independent nibble addition.
//! assert_eq!(encode_add(3), 0x83);
//! assert_eq!(encode_clc(), 0xF1);
//!
//! // HLT = 0x01, the simulators' halt.
//! assert_eq!(encode_hlt(), 0x01);
//! ```

// ===========================================================================
// Opcode high nibbles
// ===========================================================================

/// `LDM n` — load 4-bit immediate into ACC.  High nibble.  Form:
/// `0xD0 | (n & 0x0F)`.
pub const LDM_OPCODE: u8 = 0xD0;

/// `LD r` — copy register `r` into ACC.  High nibble.  Form:
/// `0xA0 | (r & 0x0F)`.
pub const LD_OPCODE: u8 = 0xA0;

/// `XCH r` — exchange register `r` with ACC.  High nibble.  Form:
/// `0xB0 | (r & 0x0F)`.  This is the 4004's STORE-equivalent —
/// it's the only way to put ACC's contents into a GP register.
pub const XCH_OPCODE: u8 = 0xB0;

/// `ADD r` — add register `r` and carry-in to ACC. High nibble. Form:
/// `0x80 | (r & 0x0F)`.
pub const ADD_OPCODE: u8 = 0x80;

/// `JUN` high nibble — unconditional jump to a 12-bit ROM address.
/// 2-byte instruction: `0100 aaaa aaaaaaaa`.
pub const JUN_OPCODE: u8 = 0x40;

/// `FIM Pp, data` — fetch an 8-bit immediate into register pair `p`.
pub const FIM_OPCODE: u8 = 0x20;

/// `WRM` — write ACC to the selected RAM character.
pub const WRM_OPCODE: u8 = 0xE0;

/// `RDM` — read the selected RAM character into ACC.
pub const RDM_OPCODE: u8 = 0xE9;

/// `WR0` base opcode — write ACC to one of four RAM status characters.
pub const WR_STATUS_OPCODE: u8 = 0xE4;

/// `RD0` base opcode — read one of four RAM status characters into ACC.
pub const RD_STATUS_OPCODE: u8 = 0xEC;

/// `DCL` — select the RAM bank named by ACC.
pub const DCL_OPCODE: u8 = 0xFD;

/// `CLC` — clear carry. Fixed single-byte encoding.
pub const CLC_OPCODE: u8 = 0xF1;

// ===========================================================================
// Canonical word constants
// ===========================================================================

/// `HLT` — the halt opcode of the repository's 4004 simulators (spec 07d).
///
/// Not an Intel instruction: `0x01` is unused on real silicon.  Both the
/// behavioural and the gate-level simulator set `halted` on it, so a program
/// ends exactly once, wherever in ROM it sits.
pub const HLT_OPCODE: u8 = 0x01;

/// `JUN 0x000`, a self-loop **only when emitted at ROM address 0**.
///
/// Anywhere else it jumps back to the start of the program, so it must not be
/// used as a return or a halt after other code (#23041); use [`HLT_OPCODE`].
pub const HALT_LOOP: [u8; 2] = [JUN_OPCODE, 0x00];

// ===========================================================================
// Capacity constants
// ===========================================================================

/// Number of GP registers — 16 (`r0..r15`).  Combined with ACC,
/// this is the same 17-slot pool the `intel4004-backend` allocator
/// fills before falling back to `OutOfRegisters`.
pub const GP_REGISTER_COUNT: usize = 16;

/// Maximum unsigned 4-bit immediate `LDM` can carry (= 15).
pub const LDM_MAX: i32 = 15;

/// Minimum signed 4-bit immediate `LDM` can carry (= -8 via two's
/// complement reinterpretation; `LDM` itself is unsigned, but
/// negative `Operand::Int(-1)` etc. is accepted by reinterpreting
/// the low 4 bits).
pub const LDM_MIN_SIGNED: i32 = -8;

// ===========================================================================
// encode_* helpers
// ===========================================================================

/// Encode `LDM n` as a single byte.  The 4-bit immediate `n` is
/// masked into the low nibble.  Out-of-range values are the
/// caller's responsibility (the backend range-checks at lowering
/// time).
#[inline]
pub fn encode_ldm(n: u8) -> u8 {
    LDM_OPCODE | (n & 0x0F)
}

/// Encode `LD r` as a single byte.  The 4-bit register index is
/// masked into the low nibble.
#[inline]
pub fn encode_ld(r: u8) -> u8 {
    LD_OPCODE | (r & 0x0F)
}

/// Encode `XCH r` as a single byte.
#[inline]
pub fn encode_xch(r: u8) -> u8 {
    XCH_OPCODE | (r & 0x0F)
}

/// Encode `ADD r` as a single byte. The register index is masked to four bits.
#[inline]
pub fn encode_add(r: u8) -> u8 {
    ADD_OPCODE | (r & 0x0F)
}

/// Encode `HLT`, the simulators' halt.
#[inline]
pub fn encode_hlt() -> u8 {
    HLT_OPCODE
}

/// Encode `CLC`, which clears the carry flag without changing ACC.
#[inline]
pub fn encode_clc() -> u8 {
    CLC_OPCODE
}

/// Encode `JUN addr` as 2 bytes — high nibble + 12-bit address.
///
/// `addr` is masked to 12 bits (`0x0FFF`).
#[inline]
pub fn encode_jun(addr: u16) -> [u8; 2] {
    let masked = addr & 0x0FFF;
    [
        JUN_OPCODE | ((masked >> 8) & 0x0F) as u8,
        (masked & 0xFF) as u8,
    ]
}

/// Encode `FIM Pp, data` as two bytes.
#[inline]
pub fn encode_fim(pair: u8, data: u8) -> [u8; 2] {
    [FIM_OPCODE | ((pair & 0x07) << 1), data]
}

/// Encode `SRC Pp`, which selects the RAM register and character held in pair `p`.
#[inline]
pub fn encode_src(pair: u8) -> u8 {
    FIM_OPCODE | ((pair & 0x07) << 1) | 1
}

/// Encode `WRM`.
#[inline]
pub fn encode_wrm() -> u8 {
    WRM_OPCODE
}

/// Encode `RDM`.
#[inline]
pub fn encode_rdm() -> u8 {
    RDM_OPCODE
}

/// Encode `WR0` through `WR3`.
#[inline]
pub fn encode_wr_status(index: u8) -> u8 {
    WR_STATUS_OPCODE | (index & 0x03)
}

/// Encode `RD0` through `RD3`.
#[inline]
pub fn encode_rd_status(index: u8) -> u8 {
    RD_STATUS_OPCODE | (index & 0x03)
}

/// Encode `DCL`.
#[inline]
pub fn encode_dcl() -> u8 {
    DCL_OPCODE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_ram_address_and_data_instructions() {
        assert_eq!(encode_fim(0, 0x3f), [0x20, 0x3f]);
        assert_eq!(encode_fim(7, 0xff), [0x2e, 0xff]);
        assert_eq!(encode_src(0), 0x21);
        assert_eq!(encode_src(7), 0x2f);
        assert_eq!(encode_wrm(), 0xe0);
        assert_eq!(encode_rdm(), 0xe9);
        assert_eq!(encode_wr_status(0), 0xe4);
        assert_eq!(encode_wr_status(3), 0xe7);
        assert_eq!(encode_rd_status(0), 0xec);
        assert_eq!(encode_rd_status(3), 0xef);
        assert_eq!(encode_dcl(), 0xfd);
    }
}
