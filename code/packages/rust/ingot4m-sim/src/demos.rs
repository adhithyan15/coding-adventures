//! # The demo programs
//!
//! ING04 section 11.1 names five demos. The spec gives no listings, so these are written here.
//! Four are below; the key-and-display loop needs `shift-register`, whose wiring to the core
//! the spec does not give (README, "Spec gaps").
//!
//! The bytes are spelled out because `intel-4004-assembler` does not yet know `WRR`, `WMP` or
//! `RDR` (ING04 finding F14).

/// **Blink.** Invert the ROM port, wait, repeat.
///
/// ```text
///   00  D0        LDM 0
///   01  F4  top:  CMA             ; 0000 <-> 1111
///   02  E2        WRR             ; drive the pins
///   03  70 03 d:  ISZ R0, d       ; 16 turns
///   05  71 03     ISZ R1, d       ; times 16
///   07  40 01     JUN top
/// ```
///
/// The delay costs 16 x (16 x 2 + 2) = 544 clocks, so the pins change every
/// 544 + 2 (`JUN`) + 1 (`CMA`) + 1 (`WRR`) = 548 clocks, the first time at clock 3.
pub fn blink() -> Vec<u8> {
    vec![0xD0, 0xF4, 0xE2, 0x70, 0x03, 0x71, 0x03, 0x40, 0x01]
}

/// **Read a button.** Copy the input pins to the ROM port, for ever.
///
/// ```text
///   00  EA   top:  RDR
///   01  E2         WRR
///   02  40 00      JUN top        ; 4 clocks a turn
/// ```
pub fn button() -> Vec<u8> {
    vec![0xEA, 0xE2, 0x40, 0x00]
}

/// **A two-digit BCD counter**, 00 to 99: ones on the RAM port, tens on the ROM port.
///
/// ```text
///   00  F0         CLB
///   01  E1   top:  WMP            ; show the ones
///   02  F2         IAC
///   03  FB         DAA            ; 10 becomes 0 with carry
///   04  1A 01      JCN NC, top
///   06  F1         CLC
///   07  B2         XCH R2         ; tens into ACC
///   08  F2         IAC
///   09  FB         DAA
///   0A  F1         CLC
///   0B  E2         WRR            ; show the tens
///   0C  B2         XCH R2         ; put them back; ACC is the ones, 0
///   0D  40 01      JUN top
/// ```
pub fn bcd_counter() -> Vec<u8> {
    vec![
        0xF0, 0xE1, 0xF2, 0xFB, 0x1A, 0x01, 0xF1, 0xB2, 0xF2, 0xFB, 0xF1, 0xE2, 0xB2, 0x40, 0x01,
    ]
}

/// **A keypad column scan.** `KBP` turns the one pressed key of four into its number
/// (1 to 4), 0 for none and 15 for several.
///
/// ```text
///   00  EA   top:  RDR
///   01  FC         KBP
///   02  E1         WMP
///   03  40 00      JUN top
/// ```
pub fn keypad() -> Vec<u8> {
    vec![0xEA, 0xFC, 0xE1, 0x40, 0x00]
}
