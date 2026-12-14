//! DirectSound 32-byte (8x32-bit) signed 8-bit PCM circular FIFOs (`FIFO_A` / `FIFO_B`).
//!
//! Enforces fixed 32-byte capacity (`CWE-400`), tracks overrun/underrun telemetry,
//! and signals DMA1/DMA2 refill requests whenever FIFO depth drops to `<= 16` bytes.

use crate::types::{GbaAudioError, FIFO_CAPACITY_BYTES, FIFO_DMA_THRESHOLD_BYTES};

/// Fixed 32-byte circular FIFO storing signed 8-bit PCM samples (`i8`) for DirectSound A or B.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectSoundFifo {
    buf: [i8; FIFO_CAPACITY_BYTES],
    head: u8,
    tail: u8,
    depth: u8,
    /// Most recently latched signed 8-bit PCM sample held by the DirectSound DAC.
    pub latched_sample: i8,
    /// Number of bytes dropped due to FIFO overflow (`CWE-400` bounded ring).
    pub overruns: u64,
    /// Number of timer-driven sample pops while the FIFO was empty.
    pub underruns: u64,
}

impl Default for DirectSoundFifo {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectSoundFifo {
    /// Creates an empty 32-byte DirectSound FIFO.
    pub const fn new() -> Self {
        Self {
            buf: [0; FIFO_CAPACITY_BYTES],
            head: 0,
            tail: 0,
            depth: 0,
            latched_sample: 0,
            overruns: 0,
            underruns: 0,
        }
    }

    /// Resets the FIFO buffer, latched sample, and telemetry counters in place (zero-alloc).
    pub fn reset(&mut self) {
        self.buf.fill(0);
        self.head = 0;
        self.tail = 0;
        self.depth = 0;
        self.latched_sample = 0;
        self.overruns = 0;
        self.underruns = 0;
    }

    /// Clears queued FIFO bytes (`SOUNDCNT_H` FIFO reset bit) without resetting telemetry.
    pub fn clear_queue(&mut self) {
        self.buf.fill(0);
        self.head = 0;
        self.tail = 0;
        self.depth = 0;
        self.latched_sample = 0;
    }

    /// Returns the number of queued signed 8-bit samples (`0..=32`).
    #[inline]
    pub const fn depth(&self) -> usize {
        self.depth as usize
    }

    /// Returns `true` if the FIFO is empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.depth == 0
    }

    /// Returns `true` if the FIFO has reached its 32-byte capacity.
    #[inline]
    pub const fn is_full(&self) -> bool {
        (self.depth as usize) >= FIFO_CAPACITY_BYTES
    }

    /// Returns `true` when FIFO depth is `<= 16` bytes, requesting a 4-word DMA1/DMA2 refill.
    #[inline]
    pub const fn needs_dma_refill(&self) -> bool {
        (self.depth as usize) <= FIFO_DMA_THRESHOLD_BYTES
    }

    /// Pushes one signed 8-bit PCM sample, returning `Err(FifoOverflow)` atomically if full.
    pub fn try_push_i8(&mut self, sample: i8) -> Result<(), GbaAudioError> {
        if self.is_full() {
            self.overruns = self.overruns.saturating_add(1);
            return Err(GbaAudioError::FifoOverflow {
                depth: self.depth as usize,
            });
        }
        let idx = self.head as usize;
        self.buf[idx] = sample;
        self.head = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
        self.depth += 1;
        Ok(())
    }

    /// Atomically pushes a 32-bit little-endian word (4 signed 8-bit samples),
    /// rejecting with `Err(FifoOverflow)` if fewer than 4 free bytes remain.
    pub fn try_push_u32(&mut self, word: u32) -> Result<(), GbaAudioError> {
        if (self.depth as usize) + 4 > FIFO_CAPACITY_BYTES {
            self.overruns = self.overruns.saturating_add(1);
            return Err(GbaAudioError::FifoOverflow {
                depth: self.depth as usize,
            });
        }
        let bytes = word.to_le_bytes();
        for b in bytes {
            let idx = self.head as usize;
            self.buf[idx] = b as i8;
            self.head = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
            self.depth += 1;
        }
        Ok(())
    }

    /// Pops one signed 8-bit PCM sample, returning `Err(FifoUnderflow)` if empty.
    pub fn try_pop_i8(&mut self) -> Result<i8, GbaAudioError> {
        if self.depth == 0 {
            self.underruns = self.underruns.saturating_add(1);
            return Err(GbaAudioError::FifoUnderflow);
        }
        let idx = self.tail as usize;
        let sample = self.buf[idx];
        self.tail = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
        self.depth -= 1;
        self.latched_sample = sample;
        Ok(sample)
    }

    /// Hardware MMIO 16-bit write (`2` little-endian `i8` samples); drops excess bytes on full FIFO.
    pub fn push_halfword_mmio(&mut self, value: u16) {
        let bytes = value.to_le_bytes();
        for b in bytes {
            if self.is_full() {
                self.overruns = self.overruns.saturating_add(1);
            } else {
                let idx = self.head as usize;
                self.buf[idx] = b as i8;
                self.head = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
                self.depth += 1;
            }
        }
    }

    /// Hardware MMIO 32-bit write (`4` little-endian `i8` samples); drops excess bytes on full FIFO.
    pub fn push_word_mmio(&mut self, value: u32) {
        let bytes = value.to_le_bytes();
        for b in bytes {
            if self.is_full() {
                self.overruns = self.overruns.saturating_add(1);
            } else {
                let idx = self.head as usize;
                self.buf[idx] = b as i8;
                self.head = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
                self.depth += 1;
            }
        }
    }

    /// Pops one sample on a DirectSound timer overflow, returning `(latched_sample, needs_dma_refill)`.
    ///
    /// If the FIFO is empty, increments `underruns`, outputs `0`, and still reports `needs_dma_refill = true`.
    pub fn pop_on_timer_overflow(&mut self) -> (i8, bool) {
        if self.depth == 0 {
            self.underruns = self.underruns.saturating_add(1);
            self.latched_sample = 0;
        } else {
            let idx = self.tail as usize;
            self.latched_sample = self.buf[idx];
            self.tail = ((idx + 1) % FIFO_CAPACITY_BYTES) as u8;
            self.depth -= 1;
        }
        (self.latched_sample, self.needs_dma_refill())
    }
}
