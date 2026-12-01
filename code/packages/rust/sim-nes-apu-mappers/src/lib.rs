//! # `sim-nes-apu-mappers` — Ricoh 2A03 NES APU & Cartridge Mappers (`GAME27b`)
//!
//! Pure Tier 0 (`"capabilities": []`, [`PureCapabilities`], `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`) hardware simulation of the NES Ricoh 2A03 Audio
//! Processing Unit, hardened iNES (`NES\x1a`) ROM parser, cartridge mappers
//! (`NROM`, `MMC1`, `MMC3`), and integrated [`NesConsoleBus`]:
//!
//! - **Ricoh 2A03 APU (`$4000`–`$4017`):** Pulse 1 & 2 (4 duty cycles, 11-bit
//!   timer, length counter, volume envelope, sweep unit with Pulse 1
//!   one's-complement vs Pulse 2 two's-complement negate quirk), Triangle
//!   (32-step DAC, 7-bit linear counter), Noise (15-bit LFSR seeded `1`,
//!   mode bit-1 vs bit-6, 16-entry NTSC period table), DMC (`$4010`–`$4013`,
//!   7-bit DAC, `$C000 + A*64` wrapping `$FFFF -> $8000` via bounded
//!   [`DmcMemoryReader`]), `$4015` status, `$4017` 4-step/5-step frame counter,
//!   authentic zero-guarded non-linear mixer, and zero-alloc deterministic
//!   downsampling (`1.789773 MHz` -> `8_000..=192_000` Hz).
//! - **Hardened iNES Loader & Mappers:** Checked-arithmetic `NES\x1a` parser
//!   with CWE-400 caps (`512 KiB` PRG, `256 KiB` CHR, `32 KiB` PRG-RAM),
//!   `NROM` (0), `MMC1` (1), and `MMC3` (4) with PPU A12 rising-edge scanline
//!   IRQ wired directly to [`sim_nes_ppu::ChrBus`].
//! - **Integrated Console Bus:** [`NesConsoleBus`] bridges `Ppu2C02`, `Apu2A03`,
//!   `Cartridge`, 2 KiB CPU RAM, and [`mos6502_simulator::Mos6502Simulator`]
//!   with NMI/IRQ/OAM-DMA/DMC-DMA routing and compact boxed storage
//!   (`size_of::<NesConsoleBus>() <= 8 KiB`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Ricoh 2A03 APU (`$4000`–`$4017`) channels, frame counter, and downsampler.
pub mod apu;
/// Integrated NES console bus (`Ppu2C02` + `Apu2A03` + `Cartridge` + 6502 CPU).
pub mod bus;
/// Generated capability verification witnesses.
pub mod capabilities;
/// Typed error surface for APU, iNES loader, mappers, and console bus.
pub mod error;
/// Hardened iNES (`NES\x1a`) ROM parser and builder.
pub mod ines;
/// Cartridge mappers (`NROM`, `MMC1`, `MMC3`) wired to `sim-nes-ppu::ChrBus`.
pub mod mappers;
/// Authentic 2A03 non-linear mixer, DC blocker, and `pcm-audio` / `audio-mixer-realtime` bridge.
pub mod mixer;

pub use apu::{
    compute_dmc_sample_addr, Apu2A03, ApuRenderReport, ApuStepReport, ClosureDmcReader, DmcChannel,
    DmcMemoryReader, NoiseChannel, NullDmcReader, PulseChannel, SliceDmcReader, TriangleChannel,
    DEFAULT_APU_SAMPLE_RATE_HZ, DMC_RATE_TABLE, LENGTH_TABLE, MAX_APU_STEP_CYCLES,
    NOISE_PERIOD_TABLE, NTSC_CPU_CLOCK_HZ, PULSE_DUTY_TABLE, TRIANGLE_SEQUENCE,
};
pub use bus::{
    ConsoleInstructionOutcome, ConsoleRenderReport, ConsoleStepReport, NesConsoleBus,
    CPU_RAM_BYTES, IRQ_VECTOR_ADDR, MAX_CONSOLE_INSTRUCTIONS, NMI_VECTOR_ADDR, RESET_VECTOR_ADDR,
};
pub use capabilities::PureCapabilities;
pub use error::NesApuMapperError;
pub use ines::{
    build_ines_rom, is_supported_mapper, parse_ines_header, parse_ines_rom, InesHeader, InesRom,
    CHR_ROM_BANK_SIZE, INES_HEADER_SIZE, INES_MAGIC, INES_TRAINER_SIZE, MAX_CHR_BANKS_8K,
    MAX_CHR_ROM_BYTES, MAX_PRG_BANKS_16K, MAX_PRG_RAM_BYTES, MAX_PRG_ROM_BYTES, PRG_RAM_BANK_SIZE,
    PRG_ROM_BANK_SIZE,
};
pub use mappers::{Cartridge, MapperKind};
pub use mixer::{
    export_apu_to_pcm_audio, mix_2a03_nonlinear, mix_apu_with_realtime_mixer,
    push_apu_samples_to_ring_buffer, quantize_f32_to_i16, DcBlocker, MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ,
};

/// Validates an APU CPU cycle step budget against [`MAX_APU_STEP_CYCLES`],
/// matching `validate_apu_step_budget` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::StepBudgetExceeded`] if `cycles > MAX_APU_STEP_CYCLES`.
pub const fn validate_apu_step_budget(cycles: u32) -> Result<bool, NesApuMapperError> {
    apu::validate_apu_step_budget(cycles)
}

/// Validates an audio sample rate against `8_000..=192_000` Hz, matching
/// `validate_sample_rate` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::InvalidSampleRate`] if out of range.
pub const fn validate_sample_rate(rate_hz: u32) -> Result<bool, NesApuMapperError> {
    mixer::validate_sample_rate(rate_hz)
}

/// Validates iNES ROM header bank counts and mapper ID against CWE-400 caps,
/// matching `validate_ines_header_counts` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Rejects zero PRG banks, oversized PRG/CHR banks, or unsupported mappers.
pub const fn validate_ines_header_counts(
    prg_banks_16k: u8,
    chr_banks_8k: u8,
    mapper_id: u16,
) -> Result<bool, NesApuMapperError> {
    ines::validate_ines_header_counts(prg_banks_16k, chr_banks_8k, mapper_id)
}

/// Advances a DMC DMA address by 1 byte with `$FFFF -> $8000` wrap, matching
/// `advance_dmc_address` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Total over all `u16` values; returns `Ok(next_addr)`.
pub const fn advance_dmc_address(addr: u16) -> Result<u16, NesApuMapperError> {
    apu::advance_dmc_address(addr)
}

/// Advances an APU frame sequencer step in 4-step (`0..4`) or 5-step (`0..5`)
/// mode, matching `step_frame_counter_mode` in `code/specs/sim-nes-apu-mappers.warrant`.
///
/// # Errors
///
/// Returns [`NesApuMapperError::InvalidFrameCounterStep`] if `step` is out of bounds.
pub const fn step_frame_counter_mode(
    step: u8,
    five_step_mode: bool,
) -> Result<u8, NesApuMapperError> {
    apu::step_frame_counter_mode(step, five_step_mode)
}
