//! Game Boy (LR35902 / DMG) Hardware Timers (`DIV`, `TIMA`, `TMA`, `TAC`, `$FF04`–`$FF07`).
//!
//! ## Architecture & Falling-Edge Quirk
//!
//! On DMG hardware, `DIV` (`$FF04`) is not an independent 8-bit counter; it is the
//! upper 8 bits of a continuously running 16-bit internal system counter (`sys_counter`)
//! incremented every T-cycle at `4_194_304` Hz (`DIV` increments at `16_384` Hz).
//!
//! ```text
//!  sys_counter (16-bit, +1 per T-cycle)
//!   ├── bits 15..8 ──► DIV ($FF04)
//!   └── bit mux[TAC & 0b11] ──┐
//!                             ├── AND ──► falling-edge (1 -> 0) ──► TIMA++ ──► overflow -> TMA + IRQ ($0050)
//!       TAC.2 (Enable) ───────┘
//! ```
//!
//! Because `TIMA` ticks on a **falling edge** (`1 -> 0`) of `(TAC.2 && sys_counter[bit])`:
//! - Writing **any value** to `DIV` (`$FF04`) resets all 16 bits of `sys_counter` to `0`.
//!   If `TAC.2 == 1` and the selected multiplexer bit was `1`, resetting `sys_counter`
//!   immediately produces a falling edge and increments `TIMA`!
//! - Writing to `TAC` (`$FF07`) can similarly cause a falling edge if the output bit
//!   transitions from `1` to `0` (e.g., disabling `TAC.2` or switching multiplexer bits).
//! - When `TIMA` overflows (`0xFF -> 0x00`), it reloads from `TMA` (`$FF06`) and latches
//!   Timer IRQ (`IF` bit 2, vector `$0050`).

use crate::error::ApuMbcError;
use crate::{timer_prescaler_cycles, validate_step_budget};

/// MMIO address of `DIV` (Divider Register).
pub const REG_DIV: u16 = 0xFF04;
/// MMIO address of `TIMA` (Timer Counter).
pub const REG_TIMA: u16 = 0xFF05;
/// MMIO address of `TMA` (Timer Modulo).
pub const REG_TMA: u16 = 0xFF06;
/// MMIO address of `TAC` (Timer Control).
pub const REG_TAC: u16 = 0xFF07;
/// Game Boy Timer interrupt vector (`IF` bit 2).
pub const VECTOR_TIMER: u16 = 0x0050;
/// `IF` bit mask for Timer interrupt (bit 2).
pub const IRQ_BIT_TIMER: u8 = 0x04;

/// Pure explicit-state DMG hardware timer unit (`DIV`/`TIMA`/`TMA`/`TAC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameBoyTimer {
    sys_counter: u16,
    tima: u8,
    tma: u8,
    tac: u8,
    timer_irq_pending: bool,
    total_cycles: u64,
}

impl Default for GameBoyTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl GameBoyTimer {
    /// Construct a fresh hardware timer initialized at power-on (`0`).
    pub const fn new() -> Self {
        Self {
            sys_counter: 0,
            tima: 0,
            tma: 0,
            tac: 0,
            timer_irq_pending: false,
            total_cycles: 0,
        }
    }

    /// Reset all timer registers and counters in place with zero heap allocations.
    pub fn hard_reset(&mut self) {
        self.sys_counter = 0;
        self.tima = 0;
        self.tma = 0;
        self.tac = 0;
        self.timer_irq_pending = false;
        self.total_cycles = 0;
    }

    /// Return the full 16-bit internal system counter.
    pub const fn sys_counter(&self) -> u16 {
        self.sys_counter
    }

    /// Return the current `DIV` (`$FF04`) value (`sys_counter >> 8`).
    pub const fn div(&self) -> u8 {
        (self.sys_counter >> 8) as u8
    }

    /// Return the current `TIMA` (`$FF05`) value.
    pub const fn tima(&self) -> u8 {
        self.tima
    }

    /// Return the current `TMA` (`$FF06`) value.
    pub const fn tma(&self) -> u8 {
        self.tma
    }

    /// Return the current `TAC` (`$FF07`) value (upper 5 bits read as `1`).
    pub const fn tac(&self) -> u8 {
        0xF8 | (self.tac & 0x07)
    }

    /// Return total T-cycles executed by this timer.
    pub const fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    /// Return whether a Timer IRQ (`IF` bit 2) is currently latched without clearing it.
    pub const fn timer_irq_pending(&self) -> bool {
        self.timer_irq_pending
    }

    /// Take and clear the latched Timer IRQ flag (`IF` bit 2, `$0050`).
    pub fn take_timer_irq(&mut self) -> bool {
        let was_pending = self.timer_irq_pending;
        self.timer_irq_pending = false;
        was_pending
    }

    /// Return the selected prescaler period in T-cycles for the current `TAC` (`1024/16/64/256`).
    pub fn current_prescaler_cycles(&self) -> Result<u16, ApuMbcError> {
        timer_prescaler_cycles(self.tac & 0x03)
    }

    const fn mux_shift_bit(tac: u8) -> u8 {
        match tac & 0x03 {
            0 => 9, // 4,096 Hz   (period 1,024 T-cycles -> bit 9 falling edge)
            1 => 3, // 262,144 Hz (period 16 T-cycles    -> bit 3 falling edge)
            2 => 5, // 65,536 Hz  (period 64 T-cycles    -> bit 5 falling edge)
            _ => 7, // 16,384 Hz  (period 256 T-cycles   -> bit 7 falling edge)
        }
    }

    const fn input_signal(sys_counter: u16, tac: u8) -> bool {
        let enabled = (tac & 0x04) != 0;
        let bit = Self::mux_shift_bit(tac);
        enabled && (((sys_counter >> bit) & 1) != 0)
    }

    fn increment_tima(&mut self) {
        let next = self.tima.wrapping_add(1);
        if next == 0 {
            self.tima = self.tma;
            self.timer_irq_pending = true;
        } else {
            self.tima = next;
        }
    }

    /// Read a timer register (`$FF04..=$FF07`).
    pub fn read_register(&self, addr: u16) -> Result<u8, ApuMbcError> {
        match addr {
            REG_DIV => Ok(self.div()),
            REG_TIMA => Ok(self.tima),
            REG_TMA => Ok(self.tma),
            REG_TAC => Ok(self.tac()),
            _ => Err(ApuMbcError::AddressOutOfBounds { addr }),
        }
    }

    /// Write a timer register (`$FF04..=$FF07`), preserving DMG falling-edge quirks.
    pub fn write_register(&mut self, addr: u16, value: u8) -> Result<(), ApuMbcError> {
        match addr {
            REG_DIV => {
                let prev = Self::input_signal(self.sys_counter, self.tac);
                self.sys_counter = 0;
                let next = Self::input_signal(self.sys_counter, self.tac);
                if prev && !next {
                    self.increment_tima();
                }
                Ok(())
            }
            REG_TIMA => {
                self.tima = value;
                Ok(())
            }
            REG_TMA => {
                self.tma = value;
                Ok(())
            }
            REG_TAC => {
                let prev = Self::input_signal(self.sys_counter, self.tac);
                self.tac = value & 0x07;
                let next = Self::input_signal(self.sys_counter, self.tac);
                if prev && !next {
                    self.increment_tima();
                }
                Ok(())
            }
            _ => Err(ApuMbcError::AddressOutOfBounds { addr }),
        }
    }

    /// Advance the timer by `cycles` T-cycles (`<= MAX_STEP_CYCLES`), atomically
    /// rejecting oversized budgets without modifying state.
    ///
    /// Performs **zero heap allocations**.
    pub fn step_cycles(&mut self, cycles: u64) -> Result<bool, ApuMbcError> {
        validate_step_budget(cycles)?;
        if cycles == 0 {
            return Ok(false);
        }

        let prev_irq = self.timer_irq_pending;
        if (self.tac & 0x04) != 0 {
            let period_shift = u32::from(Self::mux_shift_bit(self.tac)) + 1;
            let start = u64::from(self.sys_counter);
            let end = start + cycles;
            let edges = (end >> period_shift) - (start >> period_shift);
            if edges > 0 {
                let to_first_overflow = u64::from(256u16 - u16::from(self.tima));
                if edges < to_first_overflow {
                    self.tima = self.tima.wrapping_add(edges as u8);
                } else {
                    self.timer_irq_pending = true;
                    let remaining = edges - to_first_overflow;
                    let reload_period = u64::from(256u16 - u16::from(self.tma));
                    let offset = (remaining % reload_period) as u8;
                    self.tima = self.tma.wrapping_add(offset);
                }
            }
        }

        self.sys_counter = self.sys_counter.wrapping_add((cycles & 0xFFFF) as u16);
        self.total_cycles = self.total_cycles.saturating_add(cycles);
        Ok(!prev_irq && self.timer_irq_pending)
    }
}
