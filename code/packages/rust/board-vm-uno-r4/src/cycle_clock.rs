//! # Time from the Cortex-M4's cycle counter
//!
//! The DWT unit counts CPU cycles in a 32-bit register, `CYCCNT`, which needs
//! no interrupt and runs while the CPU does. It is the Uno R4 firmware's one
//! clock: sleeps, `now_ms` and the C++ core's `micros()` and `millis()` all
//! read it. This module is the arithmetic; the firmware reads the register.
//!
//! ## Wrap
//!
//! At 48 MHz the register wraps every 89.5 s. Each read adds what passed
//! since the last one to a 64-bit total:
//!
//! ```text
//!   CYCCNT   0xFFFF_FF00  ->  0x0000_0100
//!   passed   0x0000_0100 - 0xFFFF_FF00 = 0x200   (wrapping subtraction)
//! ```
//!
//! That is exact while two reads are less than one wrap apart. A longer gap
//! loses whole wraps, so a main loop should read the clock as it idles. A
//! sleep reads it continuously and cannot miss one.
//!
//! ## No counter
//!
//! A core may lack the counter (`DWT_CTRL.NOCYCCNT`), and then the register
//! reads as a constant. A running counter has always moved between two reads,
//! so a read that finds it unmoved counts one microsecond instead. Every loop
//! on the clock still ends, but **how long it lasted is unknown**, and it
//! must be said to whoever asked:
//!
//! - a sleep reports [`SleepLength::Unknown`], which [`hal_sleep`] turns into
//!   a board fault;
//! - the clock latches as [`Reading::lost`] for good. A clock that moves only
//!   because it is read would look alive to anything watching time pass, so
//!   [`Reading::trusted_millis`] stops at the last counted value and
//!   [`hal_time`] faults.

use board_vm_runtime::HalError;

/// The Uno R4's CPU clock, in cycles.
pub const CYCLES_PER_MICROSECOND: u32 = crate::UNO_R4_WIFI.clock_hz / 1_000_000;
pub const CYCLES_PER_MILLISECOND: u32 = CYCLES_PER_MICROSECOND * 1000;

/// The running total.
#[derive(Debug, Default, Clone, Copy)]
pub struct CycleClock {
    total: u64,
    last: u32,
    started: bool,
    lost: bool,
    /// `total` at the last read before the counter was first found unmoved.
    trusted: u64,
}

/// The time at one read of the counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// Cycles since the first read.
    pub cycles: u64,
    /// False when the counter had not moved and this read guessed.
    pub counted: bool,
    /// True once any read since boot has guessed. It never clears.
    pub lost: bool,
    /// `cycles` as far as they were counted: frozen once `lost`.
    pub trusted_cycles: u64,
}

impl Reading {
    /// Microseconds, wrapping at 32 bits as `micros()` does.
    pub fn micros(&self) -> u32 {
        (self.cycles / u64::from(CYCLES_PER_MICROSECOND)) as u32
    }

    /// Milliseconds, wrapping at 32 bits as `millis()` does.
    pub fn millis(&self) -> u32 {
        (self.cycles / u64::from(CYCLES_PER_MILLISECOND)) as u32
    }

    /// Milliseconds of counted time: it stands still once the clock is lost,
    /// so a dead clock looks dead.
    pub fn trusted_millis(&self) -> u32 {
        (self.trusted_cycles / u64::from(CYCLES_PER_MILLISECOND)) as u32
    }
}

impl CycleClock {
    pub const fn new() -> Self {
        Self {
            total: 0,
            last: 0,
            started: false,
            lost: false,
            trusted: 0,
        }
    }

    /// Take in the counter's value `now`. The first call sets the zero.
    pub fn advance(&mut self, now: u32) -> Reading {
        let mut counted = true;
        if self.started {
            let mut passed = now.wrapping_sub(self.last);
            if passed == 0 {
                passed = CYCLES_PER_MICROSECOND;
                counted = false;
            }
            self.total = self.total.wrapping_add(u64::from(passed));
        }
        self.started = true;
        self.last = now;
        self.lost |= !counted;
        if !self.lost {
            self.trusted = self.total;
        }
        Reading {
            cycles: self.total,
            counted,
            lost: self.lost,
            trusted_cycles: self.trusted,
        }
    }
}

/// Whether a sleep lasted what it was asked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepLength {
    /// The counter moved at every read: at least the time asked for, at the
    /// assumed CPU clock.
    Measured,
    /// The counter did not move at some read: the sleep ended, after a time
    /// nobody knows.
    Unknown,
}

/// Read the clock until `ms` milliseconds have passed on it.
pub fn sleep_ms(mut read: impl FnMut() -> Reading, ms: u32) -> SleepLength {
    let first = read();
    let start = first.cycles;
    let target = u64::from(ms) * u64::from(CYCLES_PER_MILLISECOND);
    let mut length = if first.counted {
        SleepLength::Measured
    } else {
        SleepLength::Unknown
    };
    let mut now = start;
    while now.wrapping_sub(start) < target {
        let reading = read();
        if !reading.counted {
            length = SleepLength::Unknown;
        }
        now = reading.cycles;
    }
    length
}

/// A program's sleep: the wait, then a board fault if its length is unknown.
/// The wait has ended either way, so nothing hangs.
pub fn hal_sleep(read: impl FnMut() -> Reading, ms: u32) -> Result<(), HalError> {
    match sleep_ms(read, ms) {
        SleepLength::Measured => Ok(()),
        SleepLength::Unknown => Err(HalError::BoardFault),
    }
}

/// A program's `time.now_ms`: a board fault once the clock is lost, so that a
/// made-up reading never reaches it as time.
pub fn hal_time(reading: Reading) -> Result<u32, HalError> {
    if reading.lost {
        Err(HalError::BoardFault)
    } else {
        Ok(reading.millis())
    }
}
