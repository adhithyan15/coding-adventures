//! GBA 4-Channel DMA Controller (`DMA0`–`DMA3`, `0x0400_00B0`–`0x0400_00DF`).
//!
//! Priority order is `DMA0 > DMA1 > DMA2 > DMA3`.
//! Hardware word counts map `0` -> `0x4000` (`16_384`) for `DMA0`–`DMA2` and
//! `0` -> `0x1_0000` (`65_536`) for `DMA3`, capping loop iterations against
//! `CWE-400`/`CWE-835`. Unaligned 16/32-bit MMIO or transfer addresses fail
//! with [`GbaError::UnalignedAccess`] (`CWE-843`).

use crate::types::{
    check_alignment, DmaAddrControl, DmaStartTiming, GbaError, DMA_CHANNELS, DMA_MAX_WORDS_012,
    DMA_MAX_WORDS_3, IRQ_DMA0, IRQ_DMA1, IRQ_DMA2, IRQ_DMA3,
};

/// Base MMIO address of the DMA register bank (`DMA0SAD`).
pub const DMA_MMIO_BASE: u32 = 0x0400_00B0;

/// Inclusive end MMIO address of the DMA register bank (`DMA3CNT_H + 1`).
pub const DMA_MMIO_END: u32 = 0x0400_00DF;

/// Stride in bytes between consecutive DMA channel register blocks.
pub const DMA_CHANNEL_STRIDE: u32 = 12;

/// Number of 32-bit words transferred per GBA Sound FIFO DMA refill (`4` words = `16` bytes).
pub const SOUND_FIFO_DMA_WORDS: u32 = 4;

/// Explicit memory bus interface used by the 4-channel GBA DMA controller.
///
/// Keeping bus reads/writes behind an explicit trait avoids ambient memory
/// access and lets `GAME29b` (`sim-gba-audio-timer`) and `bridge_arm7` share
/// the exact same DMA engine.
pub trait GbaMemoryBus {
    /// Reads an aligned 16-bit halfword from `addr`.
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError>;
    /// Writes an aligned 16-bit halfword to `addr`.
    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError>;
    /// Reads an aligned 32-bit word from `addr`.
    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError>;
    /// Writes an aligned 32-bit word to `addr`.
    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError>;
}

/// Summary of work performed by one DMA scheduling pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DmaRunSummary {
    /// Bitmask of DMA channels (`bit 0..=3`) that completed at least one transfer.
    pub channels_run: u8,
    /// Total 16-bit/32-bit units transferred across all channels in this pass.
    pub units_transferred: u32,
    /// Total bytes transferred across all channels in this pass.
    pub bytes_transferred: u32,
    /// `IF` IRQ bits (`IRQ_DMA0..=IRQ_DMA3`) raised by completing channels.
    pub irq_flags: u16,
}

/// Register and internal latch state for a single GBA DMA channel (`0..=3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DmaChannelState {
    /// Programmed `DMAxSAD` source address (masked to 27/28 bits).
    pub sad: u32,
    /// Programmed `DMAxDAD` destination address (masked to 27/28 bits).
    pub dad: u32,
    /// Programmed `DMAxCNT_L` word count register.
    pub cnt_l: u16,
    /// Programmed `DMAxCNT_H` control register.
    pub cnt_h: u16,
    /// Internal latched source address used across repeated transfers.
    pub sad_latch: u32,
    /// Internal latched destination address used across repeated transfers.
    pub dad_latch: u32,
    /// Effective word count latched on `0 -> 1` enable edge.
    pub word_count_latch: u32,
    /// `true` when an `Immediate` transfer was armed and has not run yet.
    pub pending_immediate: bool,
}

impl DmaChannelState {
    /// Returns `true` if `DMAxCNT_H` bit 15 (Enable) is set.
    #[inline]
    pub const fn enabled(&self) -> bool {
        (self.cnt_h & (1 << 15)) != 0
    }

    /// Returns `true` if `DMAxCNT_H` bit 14 (IRQ on completion) is set.
    #[inline]
    pub const fn irq_enabled(&self) -> bool {
        (self.cnt_h & (1 << 14)) != 0
    }

    /// Returns the start timing mode (`DMAxCNT_H` bits 12..=13).
    #[inline]
    pub const fn start_timing(&self) -> DmaStartTiming {
        DmaStartTiming::from_bits(self.cnt_h >> 12)
    }

    /// Returns `true` if `DMAxCNT_H` bit 10 selects 32-bit transfers (`false` = 16-bit).
    #[inline]
    pub const fn is_32bit(&self) -> bool {
        (self.cnt_h & (1 << 10)) != 0
    }

    /// Returns `true` if `DMAxCNT_H` bit 9 (Repeat) is set.
    #[inline]
    pub const fn repeat(&self) -> bool {
        (self.cnt_h & (1 << 9)) != 0
    }

    /// Returns the source address adjustment mode (`DMAxCNT_H` bits 7..=8).
    #[inline]
    pub const fn src_control(&self) -> DmaAddrControl {
        DmaAddrControl::from_bits(self.cnt_h >> 7)
    }

    /// Returns the destination address adjustment mode (`DMAxCNT_H` bits 5..=6).
    #[inline]
    pub const fn dest_control(&self) -> DmaAddrControl {
        DmaAddrControl::from_bits(self.cnt_h >> 5)
    }
}

/// Resolves a channel's effective word count from raw `DMAxCNT_L`.
#[inline]
pub const fn resolve_dma_word_count(channel: usize, raw_count: u16) -> Result<u32, GbaError> {
    match channel {
        0..=2 => {
            let masked = (raw_count as u32) & 0x3FFF;
            if masked == 0 {
                Ok(DMA_MAX_WORDS_012)
            } else {
                Ok(masked)
            }
        }
        3 => {
            if raw_count == 0 {
                Ok(DMA_MAX_WORDS_3)
            } else {
                Ok(raw_count as u32)
            }
        }
        _ => Err(GbaError::InvalidDmaChannel { channel }),
    }
}

#[inline]
const fn sad_mask(channel: usize) -> u32 {
    if channel == 0 {
        0x07FF_FFFF
    } else {
        0x0FFF_FFFF
    }
}

#[inline]
const fn dad_mask(channel: usize) -> u32 {
    if channel <= 2 {
        0x07FF_FFFF
    } else {
        0x0FFF_FFFF
    }
}

#[inline]
const fn dma_irq_bit(channel: usize) -> u16 {
    match channel {
        0 => IRQ_DMA0,
        1 => IRQ_DMA1,
        2 => IRQ_DMA2,
        _ => IRQ_DMA3,
    }
}

#[inline]
const fn step_addr(addr: u32, ctrl: DmaAddrControl, stride: u32) -> u32 {
    match ctrl {
        DmaAddrControl::Increment | DmaAddrControl::IncrementReload => addr.wrapping_add(stride),
        DmaAddrControl::Decrement => addr.wrapping_sub(stride),
        DmaAddrControl::Fixed => addr,
    }
}

/// 4-channel GBA DMA controller (`DMA0`–`DMA3`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DmaController {
    /// Channel register and latch states (`0..=3`).
    pub channels: [DmaChannelState; DMA_CHANNELS],
}

impl DmaController {
    /// Creates a new zeroed 4-channel DMA controller.
    pub const fn new() -> Self {
        Self {
            channels: [DmaChannelState {
                sad: 0,
                dad: 0,
                cnt_l: 0,
                cnt_h: 0,
                sad_latch: 0,
                dad_latch: 0,
                word_count_latch: 0,
                pending_immediate: false,
            }; DMA_CHANNELS],
        }
    }

    /// Resets all 4 DMA channels to zero in place with zero heap allocations.
    pub fn reset(&mut self) {
        self.channels.fill(DmaChannelState::default());
    }

    /// Reads an aligned 16-bit DMA register in `0x0400_00B0..=0x0400_00DE`.
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if !(DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - DMA_MMIO_BASE;
        let ch = (rel / DMA_CHANNEL_STRIDE) as usize;
        let reg = rel % DMA_CHANNEL_STRIDE;
        if ch >= DMA_CHANNELS {
            return Err(GbaError::BusFault { address: addr });
        }
        match reg {
            0x0A => Ok(self.channels[ch].cnt_h),
            // SAD, DAD, and CNT_L are write-only on GBA hardware.
            0x00 | 0x02 | 0x04 | 0x06 | 0x08 => Ok(0),
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    /// Reads an aligned 32-bit DMA register in `0x0400_00B0..=0x0400_00DC`.
    pub fn read_u32(&self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Writes an aligned 16-bit DMA register in `0x0400_00B0..=0x0400_00DE`.
    pub fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if !(DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - DMA_MMIO_BASE;
        let ch = (rel / DMA_CHANNEL_STRIDE) as usize;
        let reg = rel % DMA_CHANNEL_STRIDE;
        if ch >= DMA_CHANNELS {
            return Err(GbaError::BusFault { address: addr });
        }

        match reg {
            0x00 => {
                let next = (self.channels[ch].sad & 0xFFFF_0000) | u32::from(value);
                self.channels[ch].sad = next & sad_mask(ch);
            }
            0x02 => {
                let next = (self.channels[ch].sad & 0x0000_FFFF) | (u32::from(value) << 16);
                self.channels[ch].sad = next & sad_mask(ch);
            }
            0x04 => {
                let next = (self.channels[ch].dad & 0xFFFF_0000) | u32::from(value);
                self.channels[ch].dad = next & dad_mask(ch);
            }
            0x06 => {
                let next = (self.channels[ch].dad & 0x0000_FFFF) | (u32::from(value) << 16);
                self.channels[ch].dad = next & dad_mask(ch);
            }
            0x08 => {
                self.channels[ch].cnt_l = value;
            }
            0x0A => {
                self.write_cnt_h(ch, value)?;
            }
            _ => return Err(GbaError::BusFault { address: addr }),
        }
        Ok(())
    }

    /// Writes an aligned 32-bit DMA register in `0x0400_00B0..=0x0400_00DC`.
    pub fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if !(DMA_MMIO_BASE..=DMA_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - DMA_MMIO_BASE;
        let ch = (rel / DMA_CHANNEL_STRIDE) as usize;
        let reg = rel % DMA_CHANNEL_STRIDE;
        if ch >= DMA_CHANNELS {
            return Err(GbaError::BusFault { address: addr });
        }
        match reg {
            0x00 => {
                self.channels[ch].sad = value & sad_mask(ch);
                Ok(())
            }
            0x04 => {
                self.channels[ch].dad = value & dad_mask(ch);
                Ok(())
            }
            0x08 => {
                let cnt_l = (value & 0xFFFF) as u16;
                let cnt_h = (value >> 16) as u16;
                // Validate cnt_h before mutating cnt_l so error leaves state atomic.
                let old_cnt_l = self.channels[ch].cnt_l;
                self.channels[ch].cnt_l = cnt_l;
                if let Err(err) = self.write_cnt_h(ch, cnt_h) {
                    self.channels[ch].cnt_l = old_cnt_l;
                    return Err(err);
                }
                Ok(())
            }
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    fn write_cnt_h(&mut self, ch: usize, value: u16) -> Result<(), GbaError> {
        let masked = if ch == 3 {
            value & 0xFFE0
        } else {
            value & 0xF7E0
        };
        let enable_new = (masked & (1 << 15)) != 0;
        if enable_new {
            let src_ctrl = DmaAddrControl::from_bits(masked >> 7);
            if src_ctrl == DmaAddrControl::IncrementReload {
                return Err(GbaError::InvalidDmaControl {
                    channel: ch,
                    control: value,
                });
            }
            let timing = DmaStartTiming::from_bits(masked >> 12);
            if ch == 0 && timing == DmaStartTiming::Special {
                return Err(GbaError::InvalidDmaControl {
                    channel: ch,
                    control: value,
                });
            }
        }

        let was_enabled = self.channels[ch].enabled();
        self.channels[ch].cnt_h = masked;

        if !was_enabled && enable_new {
            let chan = &mut self.channels[ch];
            chan.sad_latch = chan.sad;
            chan.dad_latch = chan.dad;
            chan.word_count_latch = resolve_dma_word_count(ch, chan.cnt_l)?;
            chan.pending_immediate = chan.start_timing() == DmaStartTiming::Immediate;
        } else if !enable_new {
            self.channels[ch].pending_immediate = false;
        }
        Ok(())
    }

    /// Runs any channels with a pending `Immediate` transfer in priority order (`0..=3`).
    pub fn run_pending_immediate(
        &mut self,
        bus: &mut dyn GbaMemoryBus,
    ) -> Result<DmaRunSummary, GbaError> {
        let mut summary = DmaRunSummary::default();
        for ch in 0..DMA_CHANNELS {
            if self.channels[ch].enabled() && self.channels[ch].pending_immediate {
                self.channels[ch].pending_immediate = false;
                self.execute_channel(ch, bus, false, &mut summary)?;
            }
        }
        Ok(summary)
    }

    /// Triggers all enabled DMA channels configured for `timing` (`VBlank`, `HBlank`, or `Special`).
    pub fn trigger_timing(
        &mut self,
        timing: DmaStartTiming,
        bus: &mut dyn GbaMemoryBus,
    ) -> Result<DmaRunSummary, GbaError> {
        let mut summary = DmaRunSummary::default();
        for ch in 0..DMA_CHANNELS {
            if self.channels[ch].enabled() && self.channels[ch].start_timing() == timing {
                if timing == DmaStartTiming::Immediate {
                    self.channels[ch].pending_immediate = false;
                }
                let sound_fifo_mode = timing == DmaStartTiming::Special && (ch == 1 || ch == 2);
                self.execute_channel(ch, bus, sound_fifo_mode, &mut summary)?;
            }
        }
        Ok(summary)
    }

    /// `GAME29b` hook: triggers a DirectSound FIFO A (`channel == 1`) or FIFO B
    /// (`channel == 2`) refill transfer when that channel is enabled with
    /// [`DmaStartTiming::Special`].
    ///
    /// Per GBA hardware specification, Sound FIFO DMA transfers 4 x 32-bit words
    /// (`16` bytes) keeping `DAD` fixed.
    pub fn trigger_sound_fifo_dma(
        &mut self,
        channel: usize,
        bus: &mut dyn GbaMemoryBus,
    ) -> Result<DmaRunSummary, GbaError> {
        if channel != 1 && channel != 2 {
            return Err(GbaError::InvalidDmaChannel { channel });
        }
        let mut summary = DmaRunSummary::default();
        if self.channels[channel].enabled()
            && self.channels[channel].start_timing() == DmaStartTiming::Special
        {
            self.execute_channel(channel, bus, true, &mut summary)?;
        }
        Ok(summary)
    }

    fn execute_channel(
        &mut self,
        ch: usize,
        bus: &mut dyn GbaMemoryBus,
        sound_fifo: bool,
        summary: &mut DmaRunSummary,
    ) -> Result<(), GbaError> {
        let chan = self.channels[ch];
        let is_32bit = sound_fifo || chan.is_32bit();
        let width: usize = if is_32bit { 4 } else { 2 };
        let stride: u32 = width as u32;
        let word_count = if sound_fifo {
            SOUND_FIFO_DMA_WORDS
        } else if chan.word_count_latch == 0 {
            resolve_dma_word_count(ch, chan.cnt_l)?
        } else {
            chan.word_count_latch
        };

        let src_ctrl = chan.src_control();
        let dest_ctrl = if sound_fifo {
            DmaAddrControl::Fixed
        } else {
            chan.dest_control()
        };

        // Pre-validate alignment of initial latched addresses before mutating the bus (CWE-843).
        check_alignment(chan.sad_latch, width)?;
        check_alignment(chan.dad_latch, width)?;

        let mut src = chan.sad_latch;
        let mut dst = chan.dad_latch;
        for _ in 0..word_count {
            if is_32bit {
                let v = bus.read_u32(src)?;
                bus.write_u32(dst, v)?;
            } else {
                let v = bus.read_u16(src)?;
                bus.write_u16(dst, v)?;
            }
            src = step_addr(src, src_ctrl, stride) & sad_mask(ch);
            dst = step_addr(dst, dest_ctrl, stride) & dad_mask(ch);
        }

        let state = &mut self.channels[ch];
        state.sad_latch = src;
        if state.repeat() && state.start_timing() != DmaStartTiming::Immediate {
            if !sound_fifo && state.dest_control() == DmaAddrControl::IncrementReload {
                state.dad_latch = state.dad;
            } else if !sound_fifo {
                state.dad_latch = dst;
            }
            state.word_count_latch = resolve_dma_word_count(ch, state.cnt_l)?;
        } else {
            state.dad_latch = dst;
            state.cnt_h &= !(1 << 15);
        }

        summary.channels_run |= 1 << ch;
        summary.units_transferred = summary.units_transferred.saturating_add(word_count);
        summary.bytes_transferred = summary
            .bytes_transferred
            .saturating_add(word_count.saturating_mul(stride));
        if state.irq_enabled() {
            summary.irq_flags |= dma_irq_bit(ch);
        }
        Ok(())
    }
}
