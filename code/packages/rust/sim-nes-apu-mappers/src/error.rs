//! # Typed Error Surface for `sim-nes-apu-mappers` (`GAME27b`)
//!
//! Every fallible operation in the APU, iNES loader, mapper banking, and
//! integrated console bus validates inputs atomically before mutating state
//! and reports failures via [`NesApuMapperError`].

use core::fmt;

use sim_nes_ppu::PpuError;

/// Typed error surface for `sim-nes-apu-mappers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NesApuMapperError {
    /// Requested CPU/APU or instruction step budget exceeded its CWE-400 cap.
    StepBudgetExceeded {
        /// Requested step count.
        requested: u32,
        /// Maximum permitted step count.
        max: u32,
    },
    /// Audio sample rate was outside the supported `8_000..=192_000` Hz range.
    InvalidSampleRate {
        /// Offending sample rate in Hz.
        rate_hz: u32,
        /// Inclusive minimum supported sample rate in Hz.
        min_hz: u32,
        /// Inclusive maximum supported sample rate in Hz.
        max_hz: u32,
    },
    /// Checked APU MMIO register address was outside `$4000`–`$4017`.
    InvalidRegisterAddress {
        /// Offending 16-bit CPU address.
        addr: u16,
    },
    /// Checked bus address was invalid for the targeted operation.
    InvalidBusAddress {
        /// Offending 16-bit CPU address.
        addr: u16,
    },
    /// Caller-supplied buffer was smaller than required.
    BufferTooSmall {
        /// Minimum required element/byte count.
        required: usize,
        /// Actual element/byte count provided.
        actual: usize,
    },
    /// iNES header did not begin with the 4-byte `NES\x1a` magic signature.
    InvalidInesMagic,
    /// iNES ROM image ended before the declared trainer, PRG, and CHR regions.
    TruncatedRom {
        /// Minimum required byte length.
        expected: usize,
        /// Actual byte length provided.
        actual: usize,
    },
    /// iNES header declared zero 16 KiB PRG-ROM banks.
    ZeroPrgRom,
    /// Declared PRG-ROM size exceeded [`crate::ines::MAX_PRG_ROM_BYTES`].
    PrgRomTooLarge {
        /// Declared PRG-ROM byte size.
        bytes: usize,
        /// Maximum allowed PRG-ROM byte size.
        max: usize,
    },
    /// Declared CHR-ROM size exceeded [`crate::ines::MAX_CHR_ROM_BYTES`].
    ChrRomTooLarge {
        /// Declared CHR-ROM byte size.
        bytes: usize,
        /// Maximum allowed CHR-ROM byte size.
        max: usize,
    },
    /// Declared PRG-RAM size exceeded [`crate::ines::MAX_PRG_RAM_BYTES`].
    PrgRamTooLarge {
        /// Declared PRG-RAM byte size.
        bytes: usize,
        /// Maximum allowed PRG-RAM byte size.
        max: usize,
    },
    /// Cartridge mapper ID is not one of the supported mappers (`0`, `1`, `4`).
    UnsupportedMapper {
        /// Decoded iNES mapper number.
        mapper_id: u16,
    },
    /// PRG-ROM slice size was not a non-zero multiple of 16 KiB (or 8 KiB for MMC3).
    InvalidPrgBankSize {
        /// Actual PRG-ROM byte length.
        bytes: usize,
    },
    /// CHR-ROM/RAM slice size was invalid for the target mapper.
    InvalidChrBankSize {
        /// Actual CHR byte length.
        bytes: usize,
    },
    /// Checked integer arithmetic overflowed (CWE-190).
    ArithmeticOverflow {
        /// Static context naming the overflowing calculation.
        context: &'static str,
    },
    /// Frame counter step index was outside `0..4` (4-step) or `0..5` (5-step).
    InvalidFrameCounterStep {
        /// Offending step index.
        step: u8,
    },
    /// Non-finite (`NaN` or `±Inf`) floating-point sample encountered.
    NonFiniteAudioSample,
    /// Error propagated from [`sim_nes_ppu::Ppu2C02`].
    PpuBridgeError(PpuError),
    /// Error propagated from [`pcm_audio`] or [`audio_mixer_realtime`].
    AudioExportError,
    /// Error from the MOS 6502 CPU bridge (halted CPU or illegal opcode).
    CpuBridgeError {
        /// Static explanation of the failure.
        reason: &'static str,
    },
}

impl fmt::Display for NesApuMapperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepBudgetExceeded { requested, max } => {
                write!(f, "step budget {requested} exceeds maximum {max}")
            }
            Self::InvalidSampleRate {
                rate_hz,
                min_hz,
                max_hz,
            } => write!(
                f,
                "invalid sample rate {rate_hz} Hz (expected {min_hz}..={max_hz} Hz)"
            ),
            Self::InvalidRegisterAddress { addr } => {
                write!(f, "address {addr:#06X} is outside APU range $4000-$4017")
            }
            Self::InvalidBusAddress { addr } => {
                write!(f, "invalid NES console bus address {addr:#06X}")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(f, "buffer too small: need {required}, got {actual}")
            }
            Self::InvalidInesMagic => write!(f, "invalid iNES magic header (expected NES\\x1a)"),
            Self::TruncatedRom { expected, actual } => {
                write!(f, "truncated iNES ROM: need {expected} bytes, got {actual}")
            }
            Self::ZeroPrgRom => write!(f, "iNES header declares zero PRG-ROM banks"),
            Self::PrgRomTooLarge { bytes, max } => {
                write!(f, "PRG-ROM size {bytes} bytes exceeds cap {max}")
            }
            Self::ChrRomTooLarge { bytes, max } => {
                write!(f, "CHR-ROM size {bytes} bytes exceeds cap {max}")
            }
            Self::PrgRamTooLarge { bytes, max } => {
                write!(f, "PRG-RAM size {bytes} bytes exceeds cap {max}")
            }
            Self::UnsupportedMapper { mapper_id } => {
                write!(f, "unsupported NES mapper id {mapper_id}")
            }
            Self::InvalidPrgBankSize { bytes } => {
                write!(f, "invalid PRG-ROM byte size {bytes}")
            }
            Self::InvalidChrBankSize { bytes } => {
                write!(f, "invalid CHR-ROM byte size {bytes}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "checked arithmetic overflow in {context}")
            }
            Self::InvalidFrameCounterStep { step } => {
                write!(f, "invalid APU frame counter step {step}")
            }
            Self::NonFiniteAudioSample => write!(f, "non-finite audio sample rejected"),
            Self::PpuBridgeError(err) => write!(f, "PPU bridge error: {err}"),
            Self::AudioExportError => write!(f, "audio export or mixer error"),
            Self::CpuBridgeError { reason } => write!(f, "6502 console bridge error: {reason}"),
        }
    }
}

impl std::error::Error for NesApuMapperError {}

impl From<PpuError> for NesApuMapperError {
    fn from(err: PpuError) -> Self {
        Self::PpuBridgeError(err)
    }
}
