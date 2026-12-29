use super::*;

/// Status reads before `TCSTF` follows `TSTART`.
const LAG: u32 = 3;
const FLAGS: u8 = 0xF0;

/// An AGT that panics on any access the manual rules out. Each `assert!` is
/// one rule of the module's table.
struct Fake {
    module_stop: u32,
    started: bool,
    counting: bool,
    lag: u32,
    source_runs: bool,
    flags: u8,
    /// A mode register changed and the flags have not been written since.
    flags_undefined: bool,
    mode1: u8,
    mode2: u8,
    io_control: u8,
    event_select: u8,
    compare_select: u8,
    compare_a: u16,
    compare_b: u16,
    counter: u16,
    /// Waits still needed before registers may be touched.
    waits_owed: u32,
    /// `CKS` was written and no wait has followed.
    divider_unsettled: bool,
    /// The next counter read is the invalid one after low-power mode.
    counter_stale: bool,
}

/// Stopped, with every register holding something that must come back.
fn idle() -> Fake {
    Fake {
        module_stop: MSTPD_AGT0 | 1,
        started: false,
        counting: false,
        lag: 0,
        source_runs: true,
        flags: 0xA0,
        flags_undefined: false,
        mode1: 0x12,
        mode2: 0x03,
        io_control: 0x04,
        event_select: 0x04,
        compare_select: 0x11,
        compare_a: 100,
        compare_b: 200,
        counter: 1234,
        waits_owed: 0,
        divider_unsettled: false,
        counter_stale: false,
    }
}

impl Fake {
    fn accessible(&self) {
        assert_eq!(self.module_stop & MSTPD_AGT0, 0, "module is stopped");
        assert_eq!(self.waits_owed, 0, "accessed without the wait");
    }

    /// Any register but the control register.
    fn settled(&self) {
        self.accessible();
        assert_eq!(self.started, self.counting, "accessed before TCSTF agreed");
    }

    fn not_low_power(&self) {
        assert_eq!(self.mode2 & AGTMR2_LPM, 0, "accessed in low-power mode");
    }

    fn value_register(&self) {
        self.settled();
        self.not_low_power();
    }

    fn mode_write(&mut self) {
        self.settled();
        assert!(!self.counting, "mode write while counting");
        (self.flags, self.flags_undefined) = (FLAGS, true);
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
        self.accessible();
        self.not_low_power();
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
        self.accessible();
        self.not_low_power();
        if value & AGTCR_TSTOP != 0 {
            // Flags are cleared only by writing 0, forced stop or not.
            (self.started, self.counting, self.counter) = (false, false, 0xFFFF);
            self.waits_owed = 1;
        } else {
            assert_eq!(self.started, self.counting, "written before TCSTF agreed");
            let start = value & AGTCR_TSTART != 0;
            if start && !self.started {
                assert!(!self.flags_undefined, "started with undefined flags");
                assert_eq!(self.flags, 0, "started with flags set");
            }
            self.started = start;
        }
        self.lag = LAG;
        self.flags &= value;
        if value & FLAGS == 0 {
            self.flags_undefined = false;
        }
    }
    fn mode1(&mut self) -> u8 {
        self.settled();
        self.mode1
    }
    fn set_mode1(&mut self, value: u8) {
        self.mode_write();
        if (value ^ self.mode1) & 0x70 != 0 {
            assert_eq!(self.mode2 & 0x07, 0, "TCK changed with CKS set");
            assert!(!self.divider_unsettled, "TCK changed without the wait");
            self.waits_owed = 1;
        }
        self.mode1 = value;
    }
    fn mode2(&mut self) -> u8 {
        // Where low-power mode is found out, so this read cannot wait to
        // learn whether the status has settled.
        self.accessible();
        self.mode2
    }
    fn set_mode2(&mut self, value: u8) {
        if self.mode2 & AGTMR2_LPM != 0 && value == self.mode2 & !AGTMR2_LPM {
            // Leaving low-power mode, the one write made without knowing
            // whether it counts.
            self.accessible();
            (self.waits_owed, self.counter_stale) = (2, true);
        } else {
            self.mode_write();
            self.divider_unsettled = true;
        }
        self.mode2 = value;
    }
    fn io_control(&mut self) -> u8 {
        self.settled();
        self.io_control
    }
    fn set_io_control(&mut self, value: u8) {
        self.mode_write();
        self.io_control = value;
    }
    fn event_select(&mut self) -> u8 {
        self.settled();
        self.event_select
    }
    fn set_event_select(&mut self, value: u8) {
        self.mode_write();
        self.event_select = value;
    }
    fn compare_select(&mut self) -> u8 {
        self.settled();
        self.compare_select
    }
    fn set_compare_select(&mut self, value: u8) {
        self.mode_write();
        self.compare_select = value;
    }
    fn compare_a(&mut self) -> u16 {
        self.value_register();
        self.compare_a
    }
    fn set_compare_a(&mut self, value: u16) {
        self.value_register();
        self.compare_a = value;
    }
    fn compare_b(&mut self) -> u16 {
        self.value_register();
        self.compare_b
    }
    fn set_compare_b(&mut self, value: u16) {
        self.value_register();
        self.compare_b = value;
    }
    fn counter(&mut self) -> u16 {
        self.value_register();
        if core::mem::take(&mut self.counter_stale) {
            return 0xDEAD;
        }
        self.counter
    }
    fn set_counter(&mut self, value: u16) {
        self.value_register();
        self.counter = value;
    }
    fn wait_source_cycle(&mut self) {
        self.waits_owed = self.waits_owed.saturating_sub(1);
        self.divider_unsettled = false;
    }
}

impl Fake {
    /// What `take` must leave behind, whatever it found.
    fn assert_counting_loco(&self) {
        assert!(self.started && self.counting);
        assert_eq!((self.mode1, self.mode2), (AGTMR1_TIMER_LOCO, 0));
        assert_eq!(
            (self.io_control, self.event_select, self.compare_select),
            (0, 0, 0)
        );
        assert_eq!((self.compare_a, self.compare_b), (0xFFFF, 0xFFFF));
        assert_eq!((self.counter, self.flags), (0xFFFF, 0));
    }

    fn configuration(&self) -> (u8, u8, u8, u8, u8, u16, u16) {
        (
            self.mode1,
            self.mode2,
            self.io_control,
            self.event_select,
            self.compare_select,
            self.compare_a,
            self.compare_b,
        )
    }
}

/// Take, read, give back; between the calls the module clock must be stopped,
/// as a LOCO count source requires.
fn round_trip(agt: &mut Fake) {
    let found = agt.configuration();
    let module_stop = agt.module_stop;
    let taken = take(agt).expect("taken");
    agt.assert_counting_loco();
    assert_ne!(agt.module_stop & MSTPD_AGT0, 0, "left open while counting");
    agt.counter = 0xFF00;
    assert_eq!(read_counter(agt), 0xFF00);
    assert_ne!(agt.module_stop & MSTPD_AGT0, 0, "left open after a read");
    give_back(agt, taken);
    assert!(!agt.started && !agt.counting);
    assert_eq!(agt.configuration(), found);
    assert_eq!(agt.module_stop, module_stop);
}

#[test]
fn a_stopped_timer_is_borrowed_and_given_back() {
    let mut agt = idle();
    round_trip(&mut agt);
    assert_eq!(agt.counter, 1234);
}

#[test]
fn an_accessible_module_is_given_back_accessible() {
    let mut agt = Fake {
        module_stop: 1,
        ..idle()
    };
    round_trip(&mut agt);
    assert_eq!(agt.module_stop, 1);
}

#[test]
fn a_running_timer_is_left_stopped_and_its_counter_not_guessed() {
    // Counting, and caught between a start and its status.
    for counting in [true, false] {
        let mut agt = Fake {
            started: true,
            counting,
            lag: LAG,
            mode2: 0,
            ..idle()
        };
        round_trip(&mut agt);
        // The counter is what the last load left, not a period to restart.
        assert_eq!(agt.counter, 0xFF00);
    }
    // A stop on its way.
    let mut agt = Fake {
        counting: true,
        lag: LAG,
        mode2: 0,
        ..idle()
    };
    round_trip(&mut agt);
}

#[test]
fn low_power_mode_is_left_before_anything_else_and_restored_last() {
    let mut agt = Fake {
        mode2: AGTMR2_LPM,
        ..idle()
    };
    round_trip(&mut agt);
    assert_eq!(agt.counter, 1234, "the stale first read was not kept");
}

#[test]
fn with_the_count_source_stopped_the_waits_end_and_nothing_reads_the_counter() {
    let mut agt = Fake {
        source_runs: false,
        ..idle()
    };
    let taken = take(&mut agt).expect("taken");
    assert!(!agt.counting);
    // Only TCSTF may be read here: the fake refuses the counter.
    assert_eq!(read_counter(&mut agt), 0xFFFF);
    give_back(&mut agt, taken);
    assert!(!agt.started);
    assert_eq!(agt.counter, 1234);
}

/// The waits are sized for an undivided source, so a divided one in use is
/// refused and left exactly as it was. (A stopped one is borrowed: that is
/// the `idle` fake, with `CKS` = 011b.)
#[test]
fn a_divided_source_in_use_is_refused_and_untouched() {
    for (mode2, started, counting) in [
        (0x01, true, true),
        (0x07, true, false),
        (0x04, false, true),
        (AGTMR2_LPM | 0x01, false, false),
        (AGTMR2_LPM | 0x07, true, true),
    ] {
        let found = Fake {
            mode2,
            started,
            counting,
            ..idle()
        };
        let mut agt = Fake { lag: LAG, ..found };
        let before = (agt.configuration(), agt.counter, agt.flags, agt.module_stop);
        assert_eq!(take(&mut agt), None, "{mode2:#x} {started} {counting}");
        assert_eq!(agt.started, started);
        assert_eq!(
            (agt.configuration(), agt.counter, agt.flags, agt.module_stop),
            before
        );
    }
}
