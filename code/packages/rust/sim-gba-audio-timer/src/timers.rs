//! Cascading GBA Hardware Timers 0–3 (`0x0400_0100`–`0x0400_010F`).
//!
//! Each timer features a 16-bit reload register (`TMxCNT_L` write) / live counter
//! (`TMxCNT_L` read), selectable CPU cycle prescaler (`1`, `64`, `256`, `1024`),
//! optional Count-up Cascade mode (Timers 1–3 clock on Timer `N-1` overflow), and
//! IRQ enable (`IF` bits `3..=6`).

use sim_gba_ppu_dma::{check_alignment, GbaError};

use crate::types::{
    IRQ_TIMER0, IRQ_TIMER1, IRQ_TIMER2, IRQ_TIMER3, MAX_STEP_CYCLES, TIMER_COUNT, TIMER_MMIO_BASE,
    TIMER_MMIO_END,
};

/// Timer prescaler divider (`TMxCNT_H` bits `0..=1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TimerPrescaler {
    /// System clock (`1` CPU cycle per tick, `16.78 MHz`).
    Div1 = 0,
    /// `64` CPU cycles per tick (`~262.14 kHz`).
    Div64 = 1,
    /// `256` CPU cycles per tick (`~65.54 kHz`).
    Div256 = 2,
    /// `1024` CPU cycles per tick (`~16.38 kHz`).
    Div1024 = 3,
}

impl TimerPrescaler {
    /// Decodes `TMxCNT_H` bits `0..=1`.
    #[inline]
    pub const fn from_bits(bits: u16) -> Self {
        match bits & 0x3 {
            0 => Self::Div1,
            1 => Self::Div64,
            2 => Self::Div256,
            _ => Self::Div1024,
        }
    }

    /// Returns the prescaler period in GBA CPU cycles (`1`, `64`, `256`, or `1024`).
    #[inline]
    pub const fn cycles(self) -> u32 {
        match self {
            Self::Div1 => 1,
            Self::Div64 => 64,
            Self::Div256 => 256,
            Self::Div1024 => 1024,
        }
    }
}

/// Register and internal prescaler state for a single GBA hardware timer (`0..=3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerChannelState {
    /// 16-bit reload value written via `TMxCNT_L`.
    pub reload: u16,
    /// 16-bit live up-counter read via `TMxCNT_L` (reloaded on `0 -> 1` enable and overflow).
    pub counter: u16,
    /// 16-bit control register (`TMxCNT_H`).
    pub cnt_h: u16,
    /// Sub-prescaler cycle accumulator (`0..prescaler`).
    pub sub_cycles: u32,
    /// Total lifetime overflows for diagnostics/testing.
    pub overflows: u64,
}

impl TimerChannelState {
    /// Returns `true` if `TMxCNT_H` bit 7 (Timer Enable) is set.
    #[inline]
    pub const fn enabled(&self) -> bool {
        (self.cnt_h & (1 << 7)) != 0
    }

    /// Returns `true` if `TMxCNT_H` bit 6 (Timer Overflow IRQ Enable) is set.
    #[inline]
    pub const fn irq_enabled(&self) -> bool {
        (self.cnt_h & (1 << 6)) != 0
    }

    /// Returns `true` if `TMxCNT_H` bit 2 (Count-up Cascade) is set (Timers 1–3 only).
    #[inline]
    pub const fn cascade(&self, channel: usize) -> bool {
        channel > 0 && (self.cnt_h & (1 << 2)) != 0
    }

    /// Returns the configured prescaler divider (`1`, `64`, `256`, or `1024`).
    #[inline]
    pub const fn prescaler(&self) -> TimerPrescaler {
        TimerPrescaler::from_bits(self.cnt_h)
    }
}

/// Summary of timer overflow events produced during one `step_cycles` pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerStepResult {
    /// Overflow count per timer channel (`0..=3`) during the step.
    pub overflow_counts: [u32; TIMER_COUNT],
    /// `IF` IRQ flags (`IRQ_TIMER0..=IRQ_TIMER3`) raised by enabled timer IRQs.
    pub irq_flags: u16,
}

impl TimerStepResult {
    /// Accumulates another `TimerStepResult` into `self` with saturating overflow counters.
    #[inline]
    pub fn accumulate(&mut self, other: Self) {
        for i in 0..TIMER_COUNT {
            self.overflow_counts[i] =
                self.overflow_counts[i].saturating_add(other.overflow_counts[i]);
        }
        self.irq_flags |= other.irq_flags;
    }
}

#[inline]
const fn timer_irq_bit(channel: usize) -> u16 {
    match channel {
        0 => IRQ_TIMER0,
        1 => IRQ_TIMER1,
        2 => IRQ_TIMER2,
        _ => IRQ_TIMER3,
    }
}

/// 4-channel cascading GBA Hardware Timer bank (`TM0`–`TM3`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GbaTimers {
    /// Individual timer channels `0..=3`.
    pub channels: [TimerChannelState; TIMER_COUNT],
}

impl GbaTimers {
    /// Creates a new zeroed 4-channel GBA timer bank.
    pub const fn new() -> Self {
        Self {
            channels: [TimerChannelState {
                reload: 0,
                counter: 0,
                cnt_h: 0,
                sub_cycles: 0,
                overflows: 0,
            }; TIMER_COUNT],
        }
    }

    /// Resets all 4 timer channels to zero in place with zero heap allocations.
    pub fn reset(&mut self) {
        self.channels.fill(TimerChannelState::default());
    }

    /// Reads an aligned 16-bit timer register in `0x0400_0100..=0x0400_010E`.
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        if !(TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - TIMER_MMIO_BASE;
        let ch = (rel >> 2) as usize;
        if ch >= TIMER_COUNT {
            return Err(GbaError::BusFault { address: addr });
        }
        if (rel & 2) == 0 {
            Ok(self.channels[ch].counter)
        } else {
            Ok(self.channels[ch].cnt_h)
        }
    }

    /// Writes an aligned 16-bit timer register in `0x0400_0100..=0x0400_010E`.
    pub fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        if !(TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - TIMER_MMIO_BASE;
        let ch = (rel >> 2) as usize;
        if ch >= TIMER_COUNT {
            return Err(GbaError::BusFault { address: addr });
        }
        if (rel & 2) == 0 {
            self.channels[ch].reload = value;
        } else {
            self.write_cnt_h(ch, value);
        }
        Ok(())
    }

    /// Reads an aligned 32-bit timer register pair (`TMxCNT_L` | `TMxCNT_H << 16`).
    pub fn read_u32(&self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Writes an aligned 32-bit timer register pair (`TMxCNT_L` first, then `TMxCNT_H`).
    pub fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        if !(TIMER_MMIO_BASE..=TIMER_MMIO_END).contains(&addr) {
            return Err(GbaError::BusFault { address: addr });
        }
        let rel = addr - TIMER_MMIO_BASE;
        let ch = (rel >> 2) as usize;
        if ch >= TIMER_COUNT || (rel & 2) != 0 {
            return Err(GbaError::BusFault { address: addr });
        }
        self.channels[ch].reload = (value & 0xFFFF) as u16;
        self.write_cnt_h(ch, (value >> 16) as u16);
        Ok(())
    }

    fn write_cnt_h(&mut self, ch: usize, value: u16) {
        // Timer 0 has no predecessor to cascade from; mask bit 2 off for Timer 0.
        let mask = if ch == 0 { 0x00C3 } else { 0x00C7 };
        let masked = value & mask;
        let was_enabled = self.channels[ch].enabled();
        let now_enabled = (masked & (1 << 7)) != 0;
        self.channels[ch].cnt_h = masked;
        if !was_enabled && now_enabled {
            self.channels[ch].counter = self.channels[ch].reload;
            self.channels[ch].sub_cycles = 0;
        }
    }

    /// Computes the minimum GBA CPU cycles until the next non-cascade timer overflow, if any.
    pub fn cycles_to_next_overflow(&self) -> Option<u32> {
        let mut min_cycles: Option<u32> = None;
        for ch in 0..TIMER_COUNT {
            let t = &self.channels[ch];
            if !t.enabled() || t.cascade(ch) {
                continue;
            }
            let prescaler = t.prescaler().cycles();
            let ticks_left = 0x1_0000_u32 - u32::from(t.counter);
            let cycles = ticks_left
                .saturating_mul(prescaler)
                .saturating_sub(t.sub_cycles);
            let clamped = cycles.max(1);
            min_cycles = Some(match min_cycles {
                Some(prev) => prev.min(clamped),
                None => clamped,
            });
        }
        min_cycles
    }

    /// Advances timers by `step` cycles where `step <= cycles_to_next_overflow()` (at most one
    /// direct overflow per non-cascade channel), resolving iterative count-up cascades (`0 -> 1 -> 2 -> 3`).
    pub fn advance_bounded_event(&mut self, step: u32) -> TimerStepResult {
        let mut res = TimerStepResult::default();
        if step == 0 {
            return res;
        }
        let mut overflowed_now = [false; TIMER_COUNT];

        for (ch, ovf) in overflowed_now.iter_mut().enumerate() {
            let t = &mut self.channels[ch];
            if !t.enabled() || t.cascade(ch) {
                continue;
            }
            let prescaler = t.prescaler().cycles();
            let total = u64::from(t.sub_cycles) + u64::from(step);
            let ticks = total / u64::from(prescaler);
            t.sub_cycles = (total % u64::from(prescaler)) as u32;

            let next = u64::from(t.counter) + ticks;
            if next >= 0x1_0000 {
                // Bounded by cycles_to_next_overflow(): wraps cleanly once.
                let extra = (next - 0x1_0000) as u16;
                t.counter = t.reload.wrapping_add(extra);
                t.overflows = t.overflows.saturating_add(1);
                res.overflow_counts[ch] = res.overflow_counts[ch].saturating_add(1);
                if t.irq_enabled() {
                    res.irq_flags |= timer_irq_bit(ch);
                }
                *ovf = true;
            } else {
                t.counter = next as u16;
            }
        }

        // Propagate cascade overflows iteratively (0 -> 1 -> 2 -> 3, zero recursion).
        for ch in 0..(TIMER_COUNT - 1) {
            if !overflowed_now[ch] {
                continue;
            }
            let next_ch = ch + 1;
            let next = &mut self.channels[next_ch];
            if next.enabled() && next.cascade(next_ch) {
                let (val, wrapped) = next.counter.overflowing_add(1);
                if wrapped {
                    next.counter = next.reload;
                    next.overflows = next.overflows.saturating_add(1);
                    res.overflow_counts[next_ch] = res.overflow_counts[next_ch].saturating_add(1);
                    if next.irq_enabled() {
                        res.irq_flags |= timer_irq_bit(next_ch);
                    }
                    overflowed_now[next_ch] = true;
                } else {
                    next.counter = val;
                }
            }
        }

        res
    }

    /// Advances all enabled timers by `cycles` (`1..=MAX_STEP_CYCLES`), atomic on `Err`.
    pub fn step_cycles(&mut self, cycles: u32) -> Result<TimerStepResult, GbaError> {
        if cycles == 0 || cycles > MAX_STEP_CYCLES {
            return Err(GbaError::InvalidStepCycles { cycles });
        }
        let mut total = TimerStepResult::default();
        let mut remaining = cycles;
        while remaining > 0 {
            let chunk = match self.cycles_to_next_overflow() {
                Some(next) => remaining.min(next),
                None => remaining,
            };
            let ev = self.advance_bounded_event(chunk);
            total.accumulate(ev);
            remaining -= chunk;
        }
        Ok(total)
    }
}
