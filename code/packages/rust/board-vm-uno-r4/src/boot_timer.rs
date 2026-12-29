//! # Borrowing AGT0 for the boot clock check (#24266)
//!
//! [`crate::boot_clock`] needs a timer counting LOCO for 10 ms. This takes
//! AGT0 for that and hands it back, over an injected register file, so the
//! order of the accesses is tested on the host.
//!
//! Citations are to the RA4M1 hardware manual, R01UH0887EJ0110 Rev.1.10
//! (section, then page).
//!
//! ## The rules
//!
//! | rule | where |
//! |---|---|
//! | Mode registers change only with `TSTART` = 0 and `TCSTF` = 0 | §23.4.3 p.537, §23.2.9 p.522 |
//! | `TCK` changes only with `CKS` = 000b, then wait a count-source cycle | §23.2.6 note 3 p.520 |
//! | After a mode change the four flags are undefined: write 0 before starting | §23.4.3 p.537 |
//! | After `TSTART` changes, touch nothing but `TCSTF` until it follows (3 cycles) | §23.4.1 p.536 |
//! | After a forced stop, wait a count-source cycle before further access | §23.4.6 p.537 |
//! | In low-power mode (`LPM` = 1) the counter, compare and control registers are off limits | §23.2.6 p.520 |
//! | With a LOCO count source, `MSTPD3` is 1 except while accessing AGT0; counting goes on | §23.4.10 p.538, §10.2.5 note 2 p.178 |
//! | Some resets leave AGT registers as they were: write all that are relied on | §23.4.8 p.538 |
//!
//! ## The sequence
//!
//! ```text
//!   take                               read_counter     give_back
//!   ----                               ------------     ---------
//!   MSTPD3 = 0                         MSTPD3 = 0       MSTPD3 = 0
//!   leave low-power mode, if in it     TCSTF = 1?       stop, wait TCSTF = 0
//!   stop, wait TCSTF = 0               read             CKS = 000, wait, MR1
//!   save what will be written          MSTPD3 = 1       the other registers
//!   CKS = 000, wait, TCK = LOCO, wait                   MR2 as found
//!   no pins, no compare, counter FFFF                   MSTPD3 as found
//!   flags = 0, TSTART, wait TCSTF = 1
//!   MSTPD3 = 1
//! ```
//!
//! **A timer found running is left stopped.** Its period is in the reload
//! register, which cannot be read (§23.2.1 p.516: reads give the counter),
//! and writing the counter while stopped writes the reload register too
//! (§23.3.1 p.523). Restarting it would run it with a guessed period. A timer
//! found stopped also gets its counter value back, which becomes its reload
//! value. Either way the status flags are left **undefined** by the mode
//! changes: whoever starts AGT0 next must write 0 to them first (§23.4.3
//! p.537). Nothing in these images uses AGT0, and no AGT0 interrupt is
//! enabled.
//!
//! The stop is the ordinary one (`TSTART` = 0), which keeps the counter. The
//! forced stop (`TSTOP`, which sets the counter to 0xFFFF, §23.2.1 p.516,
//! and clears `TSTART` and `TCSTF` but no status flag, §23.2.4 pp.517-518) is used only when the status does not
//! follow, as with a count source that is not running.
//!
//! ## Waits are sized for undivided LOCO
//!
//! [`AgtRegisters::wait_source_cycle`] outlasts 36 us, a cycle of the slowest
//! LOCO (and more than the sub-clock's 30.5 us). `CKS` divides either by up
//! to 128 (§23.2.6 p.520), and two waits are for the source AGT0 was *found*
//! on: after leaving low-power mode, and after a forced stop. So [`take`]
//! refuses, without writing anything, an AGT0 with `CKS` set that is running
//! or in low-power mode, rather than wait too little. A stopped one is fine:
//! `CKS` is cleared before the next wait.

use crate::boot_clock::POLL_LIMIT;

pub const AGTCR_TSTART: u8 = 1 << 0;
pub const AGTCR_TCSTF: u8 = 1 << 1;
pub const AGTCR_TSTOP: u8 = 1 << 2;
/// `AGTMR1`: timer mode, count source AGTLCLK, which is LOCO.
pub const AGTMR1_TIMER_LOCO: u8 = 0b100 << 4;
/// `AGTMR2`: low-power mode. `CKS` is bits 2 to 0.
pub const AGTMR2_LPM: u8 = 1 << 7;
/// `AGTMR2`: the count source's divider; 0 is undivided.
pub const AGTMR2_CKS: u8 = 0b111;
/// AGT0's module stop bit in `MSTPCRD`.
pub const MSTPD_AGT0: u32 = 1 << 3;

/// AGT0, its module stop register, and a way to wait.
pub trait AgtRegisters {
    fn module_stop(&mut self) -> u32;
    fn set_module_stop(&mut self, value: u32);
    fn control(&mut self) -> u8;
    fn set_control(&mut self, value: u8);
    fn mode1(&mut self) -> u8;
    fn set_mode1(&mut self, value: u8);
    fn mode2(&mut self) -> u8;
    fn set_mode2(&mut self, value: u8);
    fn io_control(&mut self) -> u8;
    fn set_io_control(&mut self, value: u8);
    fn event_select(&mut self) -> u8;
    fn set_event_select(&mut self, value: u8);
    fn compare_select(&mut self) -> u8;
    fn set_compare_select(&mut self, value: u8);
    fn compare_a(&mut self) -> u16;
    fn set_compare_a(&mut self, value: u16);
    fn compare_b(&mut self) -> u16;
    fn set_compare_b(&mut self, value: u16);
    fn counter(&mut self) -> u16;
    fn set_counter(&mut self, value: u16);
    /// Wait at least 36 us: a cycle of the slowest undivided LOCO (27.85 kHz,
    /// Table 48.22 p.1340). Not enough for a divided count source.
    fn wait_source_cycle(&mut self);
}

/// AGT0 as it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    module_stop: u32,
    mode1: u8,
    mode2: u8,
    io_control: u8,
    event_select: u8,
    compare_select: u8,
    compare_a: u16,
    compare_b: u16,
    /// `None` if it was running: then the counter is not given back.
    counter: Option<u16>,
}

/// Make AGT0's registers accessible.
fn open(agt: &mut impl AgtRegisters) {
    let value = agt.module_stop();
    agt.set_module_stop(value & !MSTPD_AGT0);
}

/// Stop AGT0's module clock again. A LOCO count carries on.
fn close(agt: &mut impl AgtRegisters) {
    let value = agt.module_stop();
    agt.set_module_stop(value | MSTPD_AGT0);
}

/// Poll, reading only the control register, until `TCSTF` agrees with
/// `counting`. Bounded: with the count source stopped it never changes.
fn status_reaches(agt: &mut impl AgtRegisters, counting: bool) -> bool {
    (0..POLL_LIMIT).any(|_| (agt.control() & AGTCR_TCSTF != 0) == counting)
}

fn force_stop(agt: &mut impl AgtRegisters) {
    agt.set_control(AGTCR_TSTOP);
    agt.wait_source_cycle();
}

/// Leave AGT0 with `TSTART` = 0 and `TCSTF` = 0.
fn stop(agt: &mut impl AgtRegisters) {
    // A start or stop may be on its way: let it arrive before writing.
    let started = agt.control() & AGTCR_TSTART != 0;
    if !status_reaches(agt, started) {
        force_stop(agt);
    } else if started {
        agt.set_control(0);
        if !status_reaches(agt, false) {
            force_stop(agt);
        }
    }
}

/// Write the two mode registers in the order the count source needs: the
/// divider to 000b, a wait, then `TCK`, then another wait.
fn set_source(agt: &mut impl AgtRegisters, mode1: u8) {
    agt.set_mode2(0);
    agt.wait_source_cycle();
    agt.set_mode1(mode1);
    agt.wait_source_cycle();
}

/// Start AGT0 counting LOCO down from 0xFFFF. `None`, with AGT0 untouched,
/// if it is in use on a divided count source.
pub fn take(agt: &mut impl AgtRegisters) -> Option<Taken> {
    let module_stop = agt.module_stop();
    open(agt);

    // Low-power mode hides the control register, so it has to be found, in
    // `AGTMR2`, and left before anything can be known about the count. That
    // one read and write cannot wait for the status. Only that bit is
    // changed, and the manual asks for two count-source cycles afterwards.
    let mode2 = agt.mode2();
    let divided = mode2 & AGTMR2_CKS != 0;
    if mode2 & AGTMR2_LPM != 0 {
        if divided {
            agt.set_module_stop(module_stop);
            return None;
        }
        agt.set_mode2(mode2 & !AGTMR2_LPM);
        agt.wait_source_cycle();
        agt.wait_source_cycle();
    }

    let running = agt.control() & (AGTCR_TSTART | AGTCR_TCSTF) != 0;
    if running && divided {
        agt.set_module_stop(module_stop);
        return None;
    }
    stop(agt);
    let counter = (!running).then(|| {
        // The first read after leaving low-power mode is not valid.
        if mode2 & AGTMR2_LPM != 0 {
            let _ = agt.counter();
        }
        agt.counter()
    });
    let taken = Taken {
        module_stop,
        mode1: agt.mode1(),
        mode2,
        io_control: agt.io_control(),
        event_select: agt.event_select(),
        compare_select: agt.compare_select(),
        compare_a: agt.compare_a(),
        compare_b: agt.compare_b(),
        counter,
    };

    set_source(agt, AGTMR1_TIMER_LOCO);
    agt.set_io_control(0);
    agt.set_event_select(0);
    agt.set_compare_select(0);
    agt.set_compare_a(0xFFFF);
    agt.set_compare_b(0xFFFF);
    agt.set_counter(0xFFFF);
    agt.set_control(0);
    agt.set_control(AGTCR_TSTART);
    // If it never counts, `read_counter` sees that and says so.
    status_reaches(agt, true);
    close(agt);
    Some(taken)
}

/// The counter of a taken AGT0; 0xFFFF, as at the start, if it is not
/// counting.
pub fn read_counter(agt: &mut impl AgtRegisters) -> u16 {
    open(agt);
    let value = if agt.control() & AGTCR_TCSTF != 0 {
        agt.counter()
    } else {
        0xFFFF
    };
    close(agt);
    value
}

/// Stop AGT0 and put back what can be: never running again.
pub fn give_back(agt: &mut impl AgtRegisters, taken: Taken) {
    open(agt);
    stop(agt);
    set_source(agt, taken.mode1);
    agt.set_io_control(taken.io_control);
    agt.set_event_select(taken.event_select);
    agt.set_compare_select(taken.compare_select);
    agt.set_compare_a(taken.compare_a);
    agt.set_compare_b(taken.compare_b);
    if let Some(counter) = taken.counter {
        agt.set_counter(counter);
    }
    // Last: it may put low-power mode back.
    agt.set_mode2(taken.mode2);
    agt.set_module_stop(taken.module_stop);
}

#[cfg(test)]
mod tests;
