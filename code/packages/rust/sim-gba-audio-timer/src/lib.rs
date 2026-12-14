//! # `sim-gba-audio-timer` (`GAME29b`)
//!
//! Pure Tier 1 (`"capabilities": []`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`)
//! deterministic simulation of the Game Boy Advance DirectSound FIFO A/B (`0x0400_00A0` /
//! `0x0400_00A4`), Legacy DMG Sound Channels 1–4 (`0x0400_0060`–`0x0400_009F`),
//! `SOUNDCNT_L`/`H`/`X`, `SOUNDBIAS` (`0x0400_0088`), and Cascading Hardware Timers 0–3
//! (`0x0400_0100`–`0x0400_010F`), wired to `sim-gba-ppu-dma` (`GAME29a`) DMA1/DMA2 Sound FIFO
//! refill hooks and `ARM7TDMI` (`bridge_arm7`).
//!
//! ## Architecture
//!
//! ```text
//!   Timers 0..3 (0x0400_0100..=0x0400_010F)
//!     16-bit reload, prescalers (1/64/256/1024), Count-up Cascade (1..3), IF bits 3..=6
//!         │
//!         ├──► Timer 0 / Timer 1 overflow ──► DirectSound FIFO A / B pop (32-byte circular i8)
//!         │                                       └── depth <= 16 ──► DMA1 / DMA2 trigger_sound_fifo_dma
//!         ▼
//!   DMG Channels 1..4 (Pulse+Sweep, Pulse, Dual-Bank Wave RAM, 15/7-bit LFSR Noise)
//!     + DirectSound A/B ──► SOUNDBIAS (0..=0x3FF) ──► 16.78 MHz -> 8..=192 kHz stereo PCM16
//! ```
//!
//! ## Security & Memory Model
//!
//! * **Pure Tier 1:** Zero ambient authority (`"capabilities": []`, [`PureCapabilities`]).
//! * **Compact Stack & Zero-Alloc Mixing:** All audio/timer structs sit well under `8 KiB`,
//!   and stereo decimation / ring-buffer mixing executes with `max_alloc_bytes: Some(0)`.
//! * **Strict `CWE-843` Alignment:** Unaligned 16-bit and 32-bit MMIO, timer, and FIFO
//!   accesses fail with [`GbaError::UnalignedAccess`].
//! * **Bounded Execution (`CWE-400`/`CWE-835`):** `step_cycles` is capped at
//!   [`MAX_STEP_CYCLES`] (`1_000_000`) and sample rates are validated in `8_000..=192_000` Hz.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod apu;
pub mod bridge_arm7;
/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;
pub mod dmg;
pub mod fifo;
pub mod timers;
pub mod types;

pub use apu::{AudioStepSummary, GbaApu, SingleEventOutcome};
pub use audio_mixer_realtime::{PcmRingBuffer, RealtimeMixerState};
pub use bridge_arm7::{Arm7AudioError, GbaAudioTimerSystem, SystemStepSummary};
pub use capabilities::PureCapabilities;
pub use dmg::{DmgNoiseChannel, DmgPulseChannel, DmgSoundUnit, DmgWaveChannel};
pub use fifo::DirectSoundFifo;
pub use pcm_audio::{PcmAudio, PcmFormat};
pub use sim_gba_ppu_dma::{
    check_alignment, DmaController, DmaRunSummary, DmaStartTiming, GbaError, GbaMemoryBus, GbaPpu,
    InterruptController, CYCLES_PER_FRAME, CYCLES_PER_SCANLINE, IRQ_DMA1, IRQ_DMA2, REG_IE, REG_IF,
    REG_IME,
};
pub use timers::{GbaTimers, TimerChannelState, TimerPrescaler, TimerStepResult};
pub use types::{
    check_mmio_alignment, clamp_soundbias_register, GbaAudioError, AUDIO_MMIO_BASE, AUDIO_MMIO_END,
    DEFAULT_SAMPLE_RATE_HZ, DEFAULT_SOUNDBIAS, DMG_FRAME_SEQ_PERIOD_CYCLES, DMG_FRAME_SEQ_STEPS,
    FIFO_CAPACITY_BYTES, FIFO_DMA_THRESHOLD_BYTES, GBA_CLOCK_HZ, IRQ_TIMER0, IRQ_TIMER1,
    IRQ_TIMER2, IRQ_TIMER3, MAX_SAMPLE_RATE_HZ, MAX_STEP_CYCLES, MIN_SAMPLE_RATE_HZ, REG_FIFO_A,
    REG_FIFO_B, REG_SOUND1CNT_H, REG_SOUND1CNT_L, REG_SOUND1CNT_X, REG_SOUND2CNT_H,
    REG_SOUND2CNT_L, REG_SOUND3CNT_H, REG_SOUND3CNT_L, REG_SOUND3CNT_X, REG_SOUND4CNT_H,
    REG_SOUND4CNT_L, REG_SOUNDBIAS, REG_SOUNDCNT_H, REG_SOUNDCNT_L, REG_SOUNDCNT_X, REG_TM0CNT_H,
    REG_TM0CNT_L, REG_TM1CNT_H, REG_TM1CNT_L, REG_TM2CNT_H, REG_TM2CNT_L, REG_TM3CNT_H,
    REG_TM3CNT_L, REG_WAVE_RAM_BASE, REG_WAVE_RAM_END, SOUNDBIAS_MAX, TIMER_COUNT, TIMER_MMIO_BASE,
    TIMER_MMIO_END,
};

// ---------------------------------------------------------------------------
// Top-level Warrant Contract Operations (`code/specs/sim-gba-audio-timer.warrant`)
// ---------------------------------------------------------------------------

/// Validates a bounded audio/timer `step_cycles` argument (`1..=1_000_000`, `CWE-400`/`CWE-835`).
pub const fn validate_audio_step_cycles(cycles: u32) -> Result<bool, GbaAudioError> {
    if cycles >= 1 && cycles <= MAX_STEP_CYCLES {
        Ok(true)
    } else {
        Err(GbaAudioError::InvalidStepCycles { cycles })
    }
}

/// Validates a GBA stereo PCM output sample rate (`8_000..=192_000` Hz, `CWE-20`/`CWE-400`).
pub const fn validate_audio_sample_rate(rate: u32) -> Result<bool, GbaAudioError> {
    if rate >= MIN_SAMPLE_RATE_HZ && rate <= MAX_SAMPLE_RATE_HZ {
        Ok(true)
    } else {
        Err(GbaAudioError::InvalidSampleRate { rate })
    }
}

/// Validates strict `CWE-843` alignment for an 8/16/32-bit audio, timer, or FIFO MMIO access.
pub const fn validate_audio_mmio_alignment(addr: u32, width: usize) -> Result<bool, GbaAudioError> {
    match check_alignment(addr, width) {
        Ok(()) => Ok(true),
        Err(_) => Err(GbaAudioError::UnalignedAccess {
            address: addr,
            width,
        }),
    }
}

/// Validates a timer channel (`0..=3`) and prescaler selector (`0..=3` -> `1`/`64`/`256`/`1024`).
pub const fn validate_timer_prescaler(channel: usize, sel: u8) -> Result<u16, GbaAudioError> {
    if channel >= TIMER_COUNT {
        return Err(GbaAudioError::InvalidTimerChannel { channel });
    }
    match sel {
        0 => Ok(1),
        1 => Ok(64),
        2 => Ok(256),
        3 => Ok(1024),
        _ => Err(GbaAudioError::InvalidPrescalerSelect { selector: sel }),
    }
}

/// Validates a `SOUNDBIAS` level (`0..=0x03FF` = `0..=1023`, `CWE-20`).
pub const fn validate_soundbias_level(bias: u16) -> Result<bool, GbaAudioError> {
    if bias <= SOUNDBIAS_MAX {
        Ok(true)
    } else {
        Err(GbaAudioError::InvalidSoundBias { bias })
    }
}

/// Validates a DirectSound FIFO depth (`0..=32`) and reports whether a DMA1/DMA2 refill is
/// requested (`depth <= 16`).
pub const fn validate_fifo_refill_needed(depth: usize) -> Result<bool, GbaAudioError> {
    if depth > FIFO_CAPACITY_BYTES {
        Err(GbaAudioError::FifoOverflow { depth })
    } else {
        Ok(depth <= FIFO_DMA_THRESHOLD_BYTES)
    }
}
