//! Core constants, MMIO register addresses, and typed errors for `sim-gba-audio-timer`.

use core::fmt;

use sim_gba_ppu_dma::{check_alignment, GbaError};

/// GBA master CPU clock frequency in Hz (`16.777216 MHz` = `16 * 1024 * 1024`).
pub const GBA_CLOCK_HZ: u32 = 16_777_216;

/// Minimum validated stereo PCM output sample rate in Hz.
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Maximum validated stereo PCM output sample rate in Hz.
pub const MAX_SAMPLE_RATE_HZ: u32 = 192_000;

/// Default GBA stereo PCM output sample rate in Hz (`32,768 Hz` = native 9-bit PWM rate).
pub const DEFAULT_SAMPLE_RATE_HZ: u32 = 32_768;

/// Hard upper bound on `step_cycles` per call (`CWE-400` / `CWE-835`).
pub const MAX_STEP_CYCLES: u32 = sim_gba_ppu_dma::MAX_STEP_CYCLES;

/// Capacity of each DirectSound PCM FIFO in bytes (`8 x 32-bit` words = `32` bytes).
pub const FIFO_CAPACITY_BYTES: usize = 32;

/// DirectSound FIFO depth threshold (`<= 16` bytes) that triggers a DMA1/DMA2 refill.
pub const FIFO_DMA_THRESHOLD_BYTES: usize = 16;

/// Maximum 10-bit `SOUNDBIAS` bias level (`0..=0x03FF`).
pub const SOUNDBIAS_MAX: u16 = 0x03FF;

/// Hardware power-on midpoint value for `SOUNDBIAS` (`0x0200`).
pub const DEFAULT_SOUNDBIAS: u16 = 0x0200;

/// Number of GBA hardware timers (`Timer 0`..=`Timer 3`).
pub const TIMER_COUNT: usize = 4;

/// Number of 512 Hz DMG frame sequencer steps (`0..8`).
pub const DMG_FRAME_SEQ_STEPS: u8 = 8;

/// GBA CPU cycles per 512 Hz DMG frame sequencer tick (`16_777_216 / 512 = 32_768`).
pub const DMG_FRAME_SEQ_PERIOD_CYCLES: u32 = 32_768;

/// `IE` / `IF` bit for Hardware Timer 0 overflow IRQ (`bit 3`).
pub const IRQ_TIMER0: u16 = 1 << 3;

/// `IE` / `IF` bit for Hardware Timer 1 overflow IRQ (`bit 4`).
pub const IRQ_TIMER1: u16 = 1 << 4;

/// `IE` / `IF` bit for Hardware Timer 2 overflow IRQ (`bit 5`).
pub const IRQ_TIMER2: u16 = 1 << 5;

/// `IE` / `IF` bit for Hardware Timer 3 overflow IRQ (`bit 6`).
pub const IRQ_TIMER3: u16 = 1 << 6;

/// Base MMIO address of the GBA Audio / Wave RAM / FIFO bank (`SOUND1CNT_L`).
pub const AUDIO_MMIO_BASE: u32 = 0x0400_0060;

/// Inclusive end MMIO address of the GBA Audio / FIFO bank (`FIFO_B + 3`..`0x0400_00AF`).
pub const AUDIO_MMIO_END: u32 = 0x0400_00AF;

/// Base MMIO address of GBA Hardware Timers 0–3 (`TM0CNT_L`).
pub const TIMER_MMIO_BASE: u32 = 0x0400_0100;

/// Inclusive end MMIO address of GBA Hardware Timers 0–3 (`TM3CNT_H + 1`).
pub const TIMER_MMIO_END: u32 = 0x0400_010F;

/// `SOUND1CNT_L` (Channel 1 Sweep, 16-bit R/W).
pub const REG_SOUND1CNT_L: u32 = 0x0400_0060;
/// `SOUND1CNT_H` (Channel 1 Duty/Length/Envelope, 16-bit R/W).
pub const REG_SOUND1CNT_H: u32 = 0x0400_0062;
/// `SOUND1CNT_X` (Channel 1 Frequency/Control, 16-bit R/W).
pub const REG_SOUND1CNT_X: u32 = 0x0400_0064;
/// `SOUND2CNT_L` (Channel 2 Duty/Length/Envelope, 16-bit R/W).
pub const REG_SOUND2CNT_L: u32 = 0x0400_0068;
/// `SOUND2CNT_H` (Channel 2 Frequency/Control, 16-bit R/W).
pub const REG_SOUND2CNT_H: u32 = 0x0400_006C;
/// `SOUND3CNT_L` (Channel 3 Wave Stop/Bank Select, 16-bit R/W).
pub const REG_SOUND3CNT_L: u32 = 0x0400_0070;
/// `SOUND3CNT_H` (Channel 3 Wave Length/Volume, 16-bit R/W).
pub const REG_SOUND3CNT_H: u32 = 0x0400_0072;
/// `SOUND3CNT_X` (Channel 3 Wave Frequency/Control, 16-bit R/W).
pub const REG_SOUND3CNT_X: u32 = 0x0400_0074;
/// `SOUND4CNT_L` (Channel 4 Noise Length/Envelope, 16-bit R/W).
pub const REG_SOUND4CNT_L: u32 = 0x0400_0078;
/// `SOUND4CNT_H` (Channel 4 Noise Frequency/LFSR/Control, 16-bit R/W).
pub const REG_SOUND4CNT_H: u32 = 0x0400_007C;
/// `SOUNDCNT_L` (DMG Stereo Volume/Enable, 16-bit R/W).
pub const REG_SOUNDCNT_L: u32 = 0x0400_0080;
/// `SOUNDCNT_H` (DirectSound Control & DMG Volume Ratio, 16-bit R/W).
pub const REG_SOUNDCNT_H: u32 = 0x0400_0082;
/// `SOUNDCNT_X` (Master Sound Enable & DMG Active Status, 16-bit R/W).
pub const REG_SOUNDCNT_X: u32 = 0x0400_0084;
/// `SOUNDBIAS` (Sound PWM Bias & Amplitude Resolution, 16-bit R/W).
pub const REG_SOUNDBIAS: u32 = 0x0400_0088;
/// Base address of GBA dual-bank Wave Pattern RAM (`0x0400_0090..=0x0400_009F`).
pub const REG_WAVE_RAM_BASE: u32 = 0x0400_0090;
/// Inclusive end address of GBA dual-bank Wave Pattern RAM.
pub const REG_WAVE_RAM_END: u32 = 0x0400_009F;
/// `FIFO_A` (DirectSound Channel A 32-byte FIFO, write-only).
pub const REG_FIFO_A: u32 = 0x0400_00A0;
/// `FIFO_B` (DirectSound Channel B 32-byte FIFO, write-only).
pub const REG_FIFO_B: u32 = 0x0400_00A4;

/// `TM0CNT_L` (Timer 0 Counter/Reload, 16-bit R/W).
pub const REG_TM0CNT_L: u32 = 0x0400_0100;
/// `TM0CNT_H` (Timer 0 Control, 16-bit R/W).
pub const REG_TM0CNT_H: u32 = 0x0400_0102;
/// `TM1CNT_L` (Timer 1 Counter/Reload, 16-bit R/W).
pub const REG_TM1CNT_L: u32 = 0x0400_0104;
/// `TM1CNT_H` (Timer 1 Control, 16-bit R/W).
pub const REG_TM1CNT_H: u32 = 0x0400_0106;
/// `TM2CNT_L` (Timer 2 Counter/Reload, 16-bit R/W).
pub const REG_TM2CNT_L: u32 = 0x0400_0108;
/// `TM2CNT_H` (Timer 2 Control, 16-bit R/W).
pub const REG_TM2CNT_H: u32 = 0x0400_010A;
/// `TM3CNT_L` (Timer 3 Counter/Reload, 16-bit R/W).
pub const REG_TM3CNT_L: u32 = 0x0400_010C;
/// `TM3CNT_H` (Timer 3 Control, 16-bit R/W).
pub const REG_TM3CNT_H: u32 = 0x0400_010E;

/// Typed errors returned by `sim-gba-audio-timer` (`CWE-20`, `CWE-190`, `CWE-400`, `CWE-835`, `CWE-843`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GbaAudioError {
    /// A 16-bit (`addr & 1 != 0`) or 32-bit (`addr & 3 != 0`) MMIO, timer, or FIFO access was misaligned (`CWE-843`).
    UnalignedAccess {
        /// Faulting 32-bit address.
        address: u32,
        /// Requested access width in bytes (`2` or `4`), or `0` for invalid width.
        width: usize,
    },
    /// `step_cycles` was `0` or exceeded [`MAX_STEP_CYCLES`] (`CWE-400` / `CWE-835`).
    InvalidStepCycles {
        /// Offending cycle count.
        cycles: u32,
    },
    /// Output PCM sample rate was outside `8_000..=192_000` Hz (`CWE-20` / `CWE-400`).
    InvalidSampleRate {
        /// Offending sample rate in Hz.
        rate: u32,
    },
    /// Timer channel index was outside `0..=3`.
    InvalidTimerChannel {
        /// Offending timer channel index.
        channel: usize,
    },
    /// Timer prescaler selector was outside `0..=3`.
    InvalidPrescalerSelect {
        /// Offending prescaler selector.
        selector: u8,
    },
    /// `SOUNDBIAS` bias level exceeded `0..=0x03FF`.
    InvalidSoundBias {
        /// Offending bias level.
        bias: u16,
    },
    /// Caller-supplied interleaved stereo PCM buffer had an odd length or invalid size.
    InvalidOutputBuffer {
        /// Actual slice length in `i16` elements.
        element_count: usize,
    },
    /// Attempted to push into a full 32-byte DirectSound FIFO (`CWE-400`).
    FifoOverflow {
        /// Current FIFO byte depth prior to push.
        depth: usize,
    },
    /// Attempted to pop from an empty DirectSound FIFO.
    FifoUnderflow,
    /// Bus or MMIO address fault propagated from `sim-gba-ppu-dma` or audio/timer decoding.
    BusFault {
        /// Faulting 32-bit address.
        address: u32,
    },
}

impl fmt::Display for GbaAudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnalignedAccess { address, width } => {
                write!(
                    f,
                    "unaligned {width}-byte access at {address:#010x} (CWE-843)"
                )
            }
            Self::InvalidStepCycles { cycles } => {
                write!(f, "step cycles {cycles} outside 1..={MAX_STEP_CYCLES}")
            }
            Self::InvalidSampleRate { rate } => {
                write!(
                    f,
                    "sample rate {rate} Hz outside {MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ}"
                )
            }
            Self::InvalidTimerChannel { channel } => {
                write!(f, "timer channel {channel} is outside 0..=3")
            }
            Self::InvalidPrescalerSelect { selector } => {
                write!(f, "timer prescaler selector {selector} is outside 0..=3")
            }
            Self::InvalidSoundBias { bias } => {
                write!(
                    f,
                    "SOUNDBIAS level {bias:#06x} exceeds {SOUNDBIAS_MAX:#06x}"
                )
            }
            Self::InvalidOutputBuffer { element_count } => {
                write!(
                    f,
                    "interleaved stereo PCM buffer must have even length, got {element_count}"
                )
            }
            Self::FifoOverflow { depth } => {
                write!(
                    f,
                    "DirectSound FIFO overflow at depth {depth}/{FIFO_CAPACITY_BYTES}"
                )
            }
            Self::FifoUnderflow => write!(f, "DirectSound FIFO underflow (empty)"),
            Self::BusFault { address } => write!(f, "bus fault at address {address:#010x}"),
        }
    }
}

impl std::error::Error for GbaAudioError {}

impl From<GbaError> for GbaAudioError {
    fn from(err: GbaError) -> Self {
        match err {
            GbaError::UnalignedAccess { address, width } => {
                Self::UnalignedAccess { address, width }
            }
            GbaError::InvalidStepCycles { cycles } => Self::InvalidStepCycles { cycles },
            GbaError::BusFault { address } => Self::BusFault { address },
            _ => Self::BusFault { address: 0 },
        }
    }
}

/// Validates strict `CWE-843` alignment via `sim_gba_ppu_dma::check_alignment`.
#[inline]
pub const fn check_mmio_alignment(address: u32, width: usize) -> Result<(), GbaError> {
    check_alignment(address, width)
}

/// Clamps a `SOUNDBIAS` register write while preserving amplitude resolution bits `14..=15`
/// and clamping the 10-bit bias field (`0..=0x3FFF` low bits) to `0..=0x03FF`.
#[inline]
pub const fn clamp_soundbias_register(raw: u16) -> u16 {
    let resolution_bits = raw & 0xC000;
    let level = raw & 0x3FFF;
    let clamped_level = if level > SOUNDBIAS_MAX {
        SOUNDBIAS_MAX
    } else {
        level
    };
    resolution_bits | clamped_level
}
