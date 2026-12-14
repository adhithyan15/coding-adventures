//! # `sim-gameboy-apu-mbc` (`GAME28b`)
//!
//! Pure Tier 0 Game Boy (LR35902 / DMG) 4-channel Audio Processing Unit,
//! Hardware Timers, Hardened Cartridge Loader (`MBC1`/`MBC2`/`MBC3`+RTC/`MBC5`),
//! and Integrated Console Bus with `z80-simulator` bridge:
//! - DMG 4-Channel APU (`$FF10`–`$FF3F`): 512 Hz 8-step Frame Sequencer, CH1 (pulse +
//!   sweep w/ `> 2047` overflow mute & negate-to-add quirk, `NR12 & 0xF8 == 0` DAC off),
//!   CH2 (pulse), CH3 (32x4-bit Wave RAM `$FF30`–`$FF3F`, 0/100/50/25% shift), CH4
//!   (15/7-bit LFSR seeded `0x7FFF`), `NR50`/`NR51`/`NR52` (`NR52.7 == 0` zeroes
//!   `$FF10`–`$FF25` preserving Wave RAM), zero-alloc deterministic stereo decimation
//!   from `4_194_304` Hz to `8_000..=192_000` Hz.
//! - Hardware Timers (`DIV`/`TIMA`/`TMA`/`TAC`, `$FF04`–`$FF07`) with `$FF04` reset
//!   falling-edge `TIMA` tick quirk and Timer IRQ (`IF` bit 2, `$0050`).
//! - Hardened GB cartridge loader (`$0100`–`$014F`, header checksum `$014D`, ROM `<= 8 MiB`,
//!   RAM `<= 128 KiB`, checked arithmetic) + `ROM-only`, `MBC1`, `MBC2`, `MBC3` (with
//!   explicit caller-clocked `rtc_advance_seconds(u64)`, zero `SystemTime`), and `MBC5`
//!   (9-bit ROM bank where bank `0` is valid).
//! - Integrated [`GameBoyConsoleBus`] (`GameBoyPpu`, `GameBoyApu`, `GameBoyTimer`,
//!   `GameBoyCartridge`, boxed 8 KiB WRAM, 127 B HRAM, `IF`/`IE`, `z80-simulator` bridge,
//!   compact `size_of <= 8192`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod apu;
pub mod bus;
/// Generated pure-capability witness module (`PureCapabilities`).
#[allow(dead_code)]
pub mod capabilities;
pub mod cartridge;
pub mod error;
pub mod timer;

pub use apu::{
    GameBoyApu, APU_FIFO_CAPACITY_FRAMES, DEFAULT_SAMPLE_RATE_HZ, DMG_CPU_HZ,
    FRAME_SEQUENCER_PERIOD_CYCLES, MAX_SAMPLE_RATE_HZ, MAX_STEP_CYCLES, MIN_SAMPLE_RATE_HZ,
};
pub use audio_mixer_realtime::PcmRingBuffer;
pub use bus::{
    bridge_console_read, bridge_console_step_instruction, bridge_console_write,
    bridge_dispatch_console_interrupt, bridge_sync_console_to_cpu, ConsoleInterrupt,
    ConsoleStepOutcome, GameBoyConsoleBus, HRAM_SIZE, WRAM_SIZE,
};
pub use capabilities::PureCapabilities;
pub use cartridge::{
    compute_header_checksum, parse_cartridge_header, CartridgeHeader, GameBoyCartridge,
    Mbc3RtcState, MbcKind, HEADER_CART_TYPE_ADDR, HEADER_CHECKSUM_ADDR, HEADER_RAM_SIZE_ADDR,
    HEADER_ROM_SIZE_ADDR, MAX_RAM_BYTES, MAX_ROM_BYTES, MBC2_RAM_SIZE, MIN_ROM_BYTES,
    RAM_BANK_SIZE, ROM_BANK_SIZE,
};
pub use error::ApuMbcError;
pub use pcm_audio::{PcmAudio, PcmFormat};
pub use sim_gameboy_ppu::{GameBoyPpu, REG_IE, REG_IF, VECTOR_STAT, VECTOR_VBLANK};
pub use timer::{GameBoyTimer, IRQ_BIT_TIMER, REG_DIV, REG_TAC, REG_TIMA, REG_TMA, VECTOR_TIMER};
pub use z80_simulator::Z80Simulator;

// ---------------------------------------------------------------------------
// Top-level Warrant entry points (`code/specs/sim-gameboy-apu-mbc.warrant`)
// ---------------------------------------------------------------------------

/// Validate a cycle step budget (`cycles <= MAX_STEP_CYCLES`).
///
/// Mirrors `validate_step_budget` in `code/specs/sim-gameboy-apu-mbc.warrant`.
pub fn validate_step_budget(cycles: u64) -> Result<bool, ApuMbcError> {
    if cycles <= MAX_STEP_CYCLES {
        Ok(true)
    } else {
        Err(ApuMbcError::StepBudgetExceeded {
            requested: cycles,
            limit: MAX_STEP_CYCLES,
        })
    }
}

/// Validate an APU output sample rate (`8_000..=192_000` Hz).
///
/// Mirrors `validate_sample_rate` in `code/specs/sim-gameboy-apu-mbc.warrant`.
pub fn validate_sample_rate(rate_hz: u32) -> Result<bool, ApuMbcError> {
    if (MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate_hz) {
        Ok(true)
    } else {
        Err(ApuMbcError::InvalidSampleRate {
            rate_hz,
            min: MIN_SAMPLE_RATE_HZ,
            max: MAX_SAMPLE_RATE_HZ,
        })
    }
}

/// Validate cartridge ROM (`32 KiB ..= 8 MiB`) and RAM (`<= 128 KiB`) byte bounds.
///
/// Mirrors `validate_cartridge_bounds` in `code/specs/sim-gameboy-apu-mbc.warrant`.
pub fn validate_cartridge_bounds(rom_bytes: usize, ram_bytes: usize) -> Result<bool, ApuMbcError> {
    if (MIN_ROM_BYTES..=MAX_ROM_BYTES).contains(&rom_bytes) && ram_bytes <= MAX_RAM_BYTES {
        Ok(true)
    } else {
        Err(ApuMbcError::InvalidCartridgeBounds {
            rom_bytes,
            ram_bytes,
        })
    }
}

/// Advance the 512 Hz APU Frame Sequencer step index (`0..=7`, wrapping `7 -> 0`).
///
/// Mirrors `advance_frame_sequencer_step` in `code/specs/sim-gameboy-apu-mbc.warrant`.
pub fn advance_frame_sequencer_step(step_idx: u8) -> Result<u8, ApuMbcError> {
    if step_idx >= 8 {
        return Err(ApuMbcError::InvalidFrameSequencerStep { step: step_idx });
    }
    if step_idx == 7 {
        Ok(0)
    } else {
        Ok(step_idx + 1)
    }
}

/// Decode the 2-bit `TAC` clock-select index (`0..=3`) into its T-cycle period
/// (`1024`, `16`, `64`, or `256` T-cycles).
///
/// Mirrors `timer_prescaler_cycles` in `code/specs/sim-gameboy-apu-mbc.warrant`.
pub fn timer_prescaler_cycles(tac_select: u8) -> Result<u16, ApuMbcError> {
    match tac_select {
        0 => Ok(1024),
        1 => Ok(16),
        2 => Ok(64),
        3 => Ok(256),
        _ => Err(ApuMbcError::InvalidTimerSelect { select: tac_select }),
    }
}
