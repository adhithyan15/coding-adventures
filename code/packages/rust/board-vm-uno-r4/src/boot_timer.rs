//! # Borrowing AGT0 for the boot clock check (#24266)
//!
//! [`crate::boot_clock`] needs a timer counting LOCO for 10 ms. This takes
//! AGT0 for that and hands it back, over an injected register file, so the
//! order of the writes is tested on the host.
//!
//! ```text
//!   take                               give_back
//!   ----                               ---------
//!   open the module clock              force stop, wait TCSTF = 0
//!   running? force stop, wait          MR2 = 0, MR1, MR2 as found
//!   save MR1, MR2 (and the counter     counter as found, if it was stopped
//!     only if it was stopped)          module stop bit as found
//!   MR2 = 0, then MR1 = LOCO
//!   counter = 0xFFFF, TSTART
//!   wait TCSTF = 1
//! ```
//!
//! **A timer found running is left stopped.** Its period is in the reload
//! register, which cannot be read, and the forced stop (`TSTOP`) sets the
//! counter to 0xFFFF; restarting it would run it with a guessed period. The
//! forced stop also clears its underflow and compare flags. A timer found
//! stopped gets its mode and counter back, and the counter value becomes its
//! reload value, for the same reason. Nothing in these images uses AGT0.
//!
//! The order rules (mode registers only while stopped, `MR2` cleared before
//! `MR1`, `TCSTF` waited for before the counter is read) are **from memory, to
//! check against the RA4M1 manual**.

use crate::boot_clock::POLL_LIMIT;

pub const AGTCR_TSTART: u8 = 1 << 0;
pub const AGTCR_TCSTF: u8 = 1 << 1;
pub const AGTCR_TSTOP: u8 = 1 << 2;
/// `AGTMR1`: timer mode, count source LOCO.
pub const AGTMR1_TIMER_LOCO: u8 = 0b100 << 4;
/// AGT0's module stop bit in `MSTPCRD`.
pub const MSTPD_AGT0: u32 = 1 << 3;

/// AGT0 and its module stop register.
pub trait AgtRegisters {
    fn module_stop(&mut self) -> u32;
    fn set_module_stop(&mut self, value: u32);
    fn control(&mut self) -> u8;
    fn set_control(&mut self, value: u8);
    fn mode1(&mut self) -> u8;
    fn set_mode1(&mut self, value: u8);
    fn mode2(&mut self) -> u8;
    fn set_mode2(&mut self, value: u8);
    fn counter(&mut self) -> u16;
    fn set_counter(&mut self, value: u16);
}

/// AGT0 as it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    module_stop: u32,
    mode1: u8,
    mode2: u8,
    /// `None` if it was running: then the counter is not given back.
    counter: Option<u16>,
}

/// Poll until `TCSTF` reads as `counting`. Bounded: with the count source
/// stopped it never changes, which the measurement then reports.
fn wait_for_status(agt: &mut impl AgtRegisters, counting: bool) {
    for _ in 0..POLL_LIMIT {
        if (agt.control() & AGTCR_TCSTF != 0) == counting {
            return;
        }
    }
}

fn force_stop(agt: &mut impl AgtRegisters) {
    agt.set_control(AGTCR_TSTOP);
    wait_for_status(agt, false);
}

/// Start AGT0 counting LOCO down from 0xFFFF.
pub fn take(agt: &mut impl AgtRegisters) -> Taken {
    let module_stop = agt.module_stop();
    agt.set_module_stop(module_stop & !MSTPD_AGT0);
    let running = agt.control() & (AGTCR_TSTART | AGTCR_TCSTF) != 0;
    if running {
        force_stop(agt);
    }
    let taken = Taken {
        module_stop,
        mode1: agt.mode1(),
        mode2: agt.mode2(),
        counter: if running { None } else { Some(agt.counter()) },
    };
    agt.set_mode2(0);
    agt.set_mode1(AGTMR1_TIMER_LOCO);
    agt.set_counter(0xFFFF);
    agt.set_control(AGTCR_TSTART);
    wait_for_status(agt, true);
    taken
}

/// Stop AGT0 and put back what can be: never running again.
pub fn give_back(agt: &mut impl AgtRegisters, taken: Taken) {
    force_stop(agt);
    agt.set_mode2(0);
    agt.set_mode1(taken.mode1);
    agt.set_mode2(taken.mode2);
    if let Some(counter) = taken.counter {
        agt.set_counter(counter);
    }
    agt.set_module_stop(taken.module_stop);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Status reads before `TCSTF` follows `TSTART`.
    const LAG: u32 = 3;

    /// An AGT that panics on the accesses the hardware would mishandle.
    struct Fake {
        module_stop: u32,
        started: bool,
        counting: bool,
        lag: u32,
        source_runs: bool,
        mode1: u8,
        mode2: u8,
        counter: u16,
        flags: u8,
    }

    fn idle() -> Fake {
        Fake {
            module_stop: MSTPD_AGT0 | 1,
            started: false,
            counting: false,
            lag: 0,
            source_runs: true,
            mode1: 0x41,
            mode2: 0x02,
            counter: 1234,
            flags: 0,
        }
    }

    impl Fake {
        fn open(&self) {
            assert_eq!(self.module_stop & MSTPD_AGT0, 0, "module is stopped");
        }
        fn stopped(&self) {
            self.open();
            assert!(!self.started && !self.counting, "mode write while counting");
        }
    }

    impl AgtRegisters for Fake {
        fn module_stop(&mut self) -> u32 {
            self.module_stop
        }
        fn set_module_stop(&mut self, value: u32) {
            self.module_stop = value;
        }
        fn control(&mut self) -> u8 {
            self.open();
            if self.counting != self.started && (self.source_runs || !self.started) {
                if self.lag == 0 {
                    self.counting = self.started;
                } else {
                    self.lag -= 1;
                }
            }
            u8::from(self.started) | (u8::from(self.counting) << 1) | self.flags
        }
        fn set_control(&mut self, value: u8) {
            self.open();
            self.started = value & AGTCR_TSTART != 0;
            self.lag = LAG;
            if value & AGTCR_TSTOP != 0 {
                (self.started, self.counter, self.flags) = (false, 0xFFFF, 0);
            }
        }
        fn mode1(&mut self) -> u8 {
            self.open();
            self.mode1
        }
        fn set_mode1(&mut self, value: u8) {
            self.stopped();
            assert_eq!(self.mode2, 0, "MR1 written before MR2 was cleared");
            self.mode1 = value;
        }
        fn mode2(&mut self) -> u8 {
            self.open();
            self.mode2
        }
        fn set_mode2(&mut self, value: u8) {
            self.stopped();
            self.mode2 = value;
        }
        fn counter(&mut self) -> u16 {
            self.open();
            self.counter
        }
        fn set_counter(&mut self, value: u16) {
            self.open();
            self.counter = value;
        }
    }

    #[test]
    fn a_stopped_timer_is_borrowed_and_given_back() {
        let mut agt = idle();
        let taken = take(&mut agt);
        assert!(agt.counting, "counting before the first read");
        assert_eq!(
            (agt.mode1, agt.mode2, agt.counter),
            (AGTMR1_TIMER_LOCO, 0, 0xFFFF)
        );
        give_back(&mut agt, taken);
        assert!(!agt.started && !agt.counting);
        assert_eq!((agt.mode1, agt.mode2, agt.counter), (0x41, 0x02, 1234));
        assert_eq!(agt.module_stop, MSTPD_AGT0 | 1);
    }

    #[test]
    fn a_running_timer_is_left_stopped_and_its_counter_not_guessed() {
        let mut agt = Fake {
            module_stop: 1,
            started: true,
            counting: true,
            flags: 0xE0,
            ..idle()
        };
        let taken = take(&mut agt);
        give_back(&mut agt, taken);
        assert!(!agt.started && !agt.counting);
        assert_eq!((agt.mode1, agt.mode2), (0x41, 0x02));
        // What the forced stop left, not the 1234 it was counting at.
        assert_eq!((agt.counter, agt.flags), (0xFFFF, 0));
        assert_eq!(agt.module_stop, 1);
    }

    #[test]
    fn with_the_count_source_stopped_the_waits_still_end() {
        let mut agt = Fake {
            source_runs: false,
            ..idle()
        };
        let taken = take(&mut agt);
        assert!(!agt.counting);
        give_back(&mut agt, taken);
        assert!(!agt.started);
        assert_eq!(agt.counter, 1234);
    }
}
