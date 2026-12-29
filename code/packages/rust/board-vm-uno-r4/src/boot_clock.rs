//! # Is the CPU clock what the firmware assumes? (#24266)
//!
//! No image sets the clock tree; each runs on what the bootloader left. The
//! firmware's time, sleeps, bus timeouts and the SCI9 baud divisor all assume
//! the high-speed on-chip oscillator (HOCO) at 48 MHz. So at boot, before the
//! clock is read or a peripheral configured, two questions are asked, and the
//! VM does not start unless both answer yes.
//!
//! **1. Which clock is selected?** Read, never written (the one write the
//! check makes is to start LOCO, below, when it is stopped):
//!
//! | register and field | must be | meaning                                |
//! |--------------------|---------|----------------------------------------|
//! | `SCKSCR.CKSEL`     | 0       | the system clock is HOCO               |
//! | `SCKDIVCR.ICK`     | 0       | the CPU is not divided                 |
//! | `SCKDIVCR.PCKA`    | 0       | SCI9 and SPI at the CPU clock          |
//! | `SCKDIVCR.PCKB`    | 1       | the other peripherals at half of it    |
//! | `OFS1.HOCOFRQ1`    | 4       | HOCO is 48 MHz                         |
//!
//! **2. Does the CPU really run at that rate?** The cycle counter is compared
//! with a second oscillator, the low-speed one (LOCO, 32.768 kHz), counted by
//! a timer over [`WINDOW_TICKS`] ticks, about 10 ms:
//!
//! ```text
//!   CPU Hz = CYCCNT cycles * 32768 / LOCO ticks
//! ```
//!
//! If the bootloader left LOCO stopped, it is started and given
//! [`STABILISE_CYCLES`] to settle before the timer is. It is a fixed on-chip
//! oscillator, so starting it changes no other clock. Only a LOCO that still
//! does not tick is a fault.
//!
//! ## Tolerance
//!
//! LOCO is the coarse one: about +-15% against HOCO's +-2% (both **from
//! memory, to check against the RA4M1 manual**). A good board can therefore
//! read
//!
//! ```text
//!   48 MHz * 0.98 / 1.15 = 40.9 MHz   to   48 MHz * 1.02 / 0.85 = 57.6 MHz
//! ```
//!
//! and [`MIN_HZ`]..=[`MAX_HZ`] is 48 MHz +-20%, which holds that whole range.
//! It catches a wrong source or divider by a wide margin (8, 16 or 24 MHz).
//! It cannot separate 48 from 64 MHz, or reliably from 32: those differ only
//! in the frequency selection, which question 1 reads exactly. Neither
//! question says how accurate HOCO is to better than LOCO; that is measured
//! against a host by BVM26's hardware check.

/// LOCO's nominal frequency.
pub const REFERENCE_HZ: u32 = 32_768;
/// The shortest window measured, in reference ticks: about 10 ms.
pub const WINDOW_TICKS: u16 = 328;
/// Polls of the reference without a tick before it is called stopped. A tick
/// is 30 us; a poll is at least a cycle, so this is over 2 ms at 48 MHz.
pub const POLL_LIMIT: u32 = 100_000;
/// The wait after starting LOCO: 1 ms at 48 MHz. Its stabilisation time is
/// about 100 us at most (**from memory, to check against the RA4M1 manual**),
/// so this is ten times that.
pub const STABILISE_CYCLES: u32 = 48_000;
/// The lowest and highest CPU frequencies accepted from the measurement.
pub const MIN_HZ: u32 = 38_400_000;
pub const MAX_HZ: u32 = 57_600_000;

/// The clock selection registers, as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockRegisters {
    pub sckscr: u8,
    pub sckdivcr: u32,
    pub ofs1: u32,
}

impl ClockRegisters {
    /// What the Arduino core's `bsp_clock_cfg.h` configures.
    pub const EXPECTED: Self = Self {
        sckscr: 0,
        sckdivcr: 1 << 8,
        ofs1: 4 << 12,
    };
}

/// What the check reads. The firmware implements it with registers; a test
/// implements it with fake oscillators.
pub trait BootClockProbe {
    fn registers(&mut self) -> ClockRegisters;
    fn oscillator_running(&mut self) -> bool;
    /// Start the reference oscillator.
    fn start_oscillator(&mut self);
    /// Start the timer that counts it. Called once, with it running.
    fn start_timer(&mut self);
    /// The CPU's cycle counter.
    fn cpu_cycles(&mut self) -> u32;
    /// Reference ticks counted so far, counting up and wrapping.
    fn reference_ticks(&mut self) -> u16;
}

/// Why the VM must not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootClockFault {
    Source,
    CpuDivider,
    PeripheralDivider,
    HocoFrequency,
    /// The reference timer did not tick, so nothing was measured.
    ReferenceStopped,
    /// The cycle counter did not move across the window.
    CounterStopped,
    Frequency {
        measured_hz: u32,
    },
}

impl BootClockFault {
    /// What the host is told with the `board_fault`.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Source => "boot clock: system clock is not HOCO",
            Self::CpuDivider => "boot clock: CPU clock is divided",
            Self::PeripheralDivider => "boot clock: peripheral divider is wrong",
            Self::HocoFrequency => "boot clock: HOCO is not set to 48 MHz",
            Self::ReferenceStopped => "boot clock: reference oscillator is stopped",
            Self::CounterStopped => "boot clock: cycle counter is stopped",
            Self::Frequency { .. } => "boot clock: CPU frequency is out of tolerance",
        }
    }
}

/// Question 1: the selection, field by field.
pub fn check_registers(registers: ClockRegisters) -> Result<(), BootClockFault> {
    let field = |shift: u32| (registers.sckdivcr >> shift) & 0b111;
    if registers.sckscr & 0b111 != 0 {
        Err(BootClockFault::Source)
    } else if field(24) != 0 {
        Err(BootClockFault::CpuDivider)
    } else if field(12) != 0 || field(8) != 1 {
        Err(BootClockFault::PeripheralDivider)
    } else if (registers.ofs1 >> 12) & 0b111 != 4 {
        Err(BootClockFault::HocoFrequency)
    } else {
        Ok(())
    }
}

/// Poll until the reference has moved on from `seen`.
fn next_tick(probe: &mut impl BootClockProbe, seen: u16) -> Result<u16, BootClockFault> {
    for _ in 0..POLL_LIMIT {
        let now = probe.reference_ticks();
        if now != seen {
            return Ok(now);
        }
    }
    Err(BootClockFault::ReferenceStopped)
}

/// Question 2: the CPU's frequency by the reference, in hertz. The window
/// starts and ends on a tick edge, so its error is a poll, not a tick.
pub fn measure_hz(probe: &mut impl BootClockProbe) -> Result<u32, BootClockFault> {
    let before = probe.reference_ticks();
    let first = next_tick(probe, before)?;
    let start = probe.cpu_cycles();
    let mut last = first;
    while last.wrapping_sub(first) < WINDOW_TICKS {
        last = next_tick(probe, last)?;
    }
    let cycles = probe.cpu_cycles().wrapping_sub(start);
    if cycles == 0 {
        return Err(BootClockFault::CounterStopped);
    }
    let ticks = u64::from(last.wrapping_sub(first));
    let hz = u64::from(cycles) * u64::from(REFERENCE_HZ) / ticks;
    Ok(u32::try_from(hz).unwrap_or(u32::MAX))
}

/// Start LOCO if it is stopped, and give it time to settle. The loop is also
/// bounded by polls, so a stopped cycle counter cannot hang it; the
/// measurement then reports that counter.
fn ensure_oscillator(probe: &mut impl BootClockProbe) {
    if probe.oscillator_running() {
        return;
    }
    probe.start_oscillator();
    let start = probe.cpu_cycles();
    for _ in 0..POLL_LIMIT {
        if probe.cpu_cycles().wrapping_sub(start) >= STABILISE_CYCLES {
            return;
        }
    }
}

/// Both questions. `Ok` carries the measured frequency.
pub fn check(probe: &mut impl BootClockProbe) -> Result<u32, BootClockFault> {
    check_registers(probe.registers())?;
    ensure_oscillator(probe);
    probe.start_timer();
    let measured_hz = measure_hz(probe)?;
    if (MIN_HZ..=MAX_HZ).contains(&measured_hz) {
        Ok(measured_hz)
    } else {
        Err(BootClockFault::Frequency { measured_hz })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// A CPU at `cpu_hz` and a reference at `reference_hz`. Every read of
    /// either counter takes `POLL` CPU cycles.
    struct Fake {
        registers: ClockRegisters,
        cpu_hz: u64,
        reference_hz: u64,
        elapsed: u64,
        /// The reference freezes after this many ticks.
        reference_limit: u64,
        counter_runs: bool,
        /// LOCO's state: whether it runs, whether starting it works, and
        /// when it was started and the timer was.
        running: bool,
        starts: bool,
        started_at: Option<u64>,
        timer_at: Option<u64>,
    }

    const POLL: u64 = 20;

    fn fake(cpu_hz: u64, reference_hz: u64) -> Fake {
        Fake {
            registers: ClockRegisters::EXPECTED,
            cpu_hz,
            reference_hz,
            elapsed: 0,
            reference_limit: u64::MAX,
            counter_runs: true,
            running: true,
            starts: true,
            started_at: None,
            timer_at: None,
        }
    }

    impl BootClockProbe for Fake {
        fn registers(&mut self) -> ClockRegisters {
            self.registers
        }
        fn oscillator_running(&mut self) -> bool {
            self.running
        }
        fn start_oscillator(&mut self) {
            self.started_at = Some(self.elapsed);
            self.running = self.starts;
        }
        fn start_timer(&mut self) {
            self.timer_at = Some(self.elapsed);
        }
        fn cpu_cycles(&mut self) -> u32 {
            self.elapsed += POLL;
            // Start near the wrap, so the window crosses it.
            let start = u32::MAX - 1000;
            if self.counter_runs {
                start.wrapping_add(self.elapsed as u32)
            } else {
                start
            }
        }
        fn reference_ticks(&mut self) -> u16 {
            self.elapsed += POLL;
            assert!(self.timer_at.is_some(), "the timer is read unstarted");
            let ticks = if self.running {
                self.elapsed * self.reference_hz / self.cpu_hz
            } else {
                0
            };
            // Start near this counter's wrap too.
            65_500u16.wrapping_add(ticks.min(self.reference_limit) as u16)
        }
    }

    fn close(measured: u32, expected: u64) -> bool {
        u64::from(measured).abs_diff(expected) * 1000 < expected
    }

    /// Every corner of HOCO's and LOCO's tolerances on a good board.
    #[test]
    fn a_48_mhz_cpu_passes_at_every_corner_of_both_tolerances() {
        for cpu_hz in [47_040_000u64, 48_000_000, 48_960_000] {
            for reference_hz in [27_853u64, 32_768, 37_683] {
                let hz = check(&mut fake(cpu_hz, reference_hz)).unwrap();
                let apparent = cpu_hz * u64::from(REFERENCE_HZ) / reference_hz;
                assert!(close(hz, apparent), "{cpu_hz} {reference_hz}: {hz}");
            }
        }
    }

    #[test]
    fn a_wrong_clock_with_plausible_registers_is_out_of_tolerance() {
        for cpu_hz in [
            8_000_000u64,
            16_000_000,
            24_000_000,
            64_000_000,
            100_000_000,
        ] {
            match check(&mut fake(cpu_hz, 32_768)) {
                Err(BootClockFault::Frequency { measured_hz }) => {
                    assert!(close(measured_hz, cpu_hz), "{cpu_hz}: {measured_hz}")
                }
                other => panic!("{cpu_hz}: {other:?}"),
            }
        }
    }

    /// The edges of the accepted range: just inside passes, just outside not.
    #[test]
    fn the_range_ends_where_it_says() {
        for (cpu_hz, passes) in [
            (38_200_000u64, false),
            (38_600_000, true),
            (57_400_000, true),
            (57_800_000, false),
        ] {
            assert_eq!(check(&mut fake(cpu_hz, 32_768)).is_ok(), passes, "{cpu_hz}");
        }
    }

    #[test]
    fn a_stopped_reference_is_a_fault_from_the_start_or_part_way() {
        for limit in [0, 1, 100] {
            let mut probe = fake(48_000_000, 32_768);
            probe.reference_limit = limit;
            assert_eq!(
                check(&mut probe),
                Err(BootClockFault::ReferenceStopped),
                "{limit}"
            );
        }
        // A reference that never started is the same fault.
        assert_eq!(
            check(&mut fake(48_000_000, 0)),
            Err(BootClockFault::ReferenceStopped)
        );
    }

    #[test]
    fn a_stopped_oscillator_is_started_and_settled_before_it_is_timed() {
        let mut probe = fake(48_000_000, 32_768);
        probe.running = false;
        assert!(check(&mut probe).is_ok());
        let waited = probe.timer_at.unwrap() - probe.started_at.unwrap();
        assert!(waited >= u64::from(STABILISE_CYCLES), "{waited}");
    }

    #[test]
    fn a_running_oscillator_is_left_alone() {
        let mut probe = fake(48_000_000, 32_768);
        assert!(check(&mut probe).is_ok());
        assert_eq!(probe.started_at, None);
    }

    #[test]
    fn an_oscillator_that_will_not_start_is_the_reference_fault() {
        let mut probe = fake(48_000_000, 32_768);
        (probe.running, probe.starts) = (false, false);
        assert_eq!(check(&mut probe), Err(BootClockFault::ReferenceStopped));
        assert!(probe.started_at.is_some());
    }

    /// With the cycle counter stopped too, the settling wait still ends.
    #[test]
    fn settling_ends_with_a_stopped_counter() {
        let mut probe = fake(48_000_000, 32_768);
        (probe.running, probe.counter_runs) = (false, false);
        assert_eq!(check(&mut probe), Err(BootClockFault::CounterStopped));
    }

    #[test]
    fn a_stopped_cycle_counter_is_a_fault() {
        let mut probe = fake(48_000_000, 32_768);
        probe.counter_runs = false;
        assert_eq!(check(&mut probe), Err(BootClockFault::CounterStopped));
    }

    #[test]
    fn each_wrong_selection_is_named_before_anything_is_measured() {
        let good = ClockRegisters::EXPECTED;
        let divided = |shift: u32, value: u32| ClockRegisters {
            sckdivcr: (good.sckdivcr & !(0b111 << shift)) | (value << shift),
            ..good
        };
        let mut wrong = std::vec![
            (ClockRegisters { sckscr: 1, ..good }, BootClockFault::Source),
            (divided(24, 1), BootClockFault::CpuDivider),
            (divided(12, 1), BootClockFault::PeripheralDivider),
            (divided(8, 0), BootClockFault::PeripheralDivider),
        ];
        // HOCO at 24, 32 and 64 MHz.
        for hocofrq in [0, 2, 5] {
            wrong.push((
                ClockRegisters {
                    ofs1: hocofrq << 12,
                    ..good
                },
                BootClockFault::HocoFrequency,
            ));
        }
        for (registers, fault) in wrong {
            let mut probe = fake(48_000_000, 32_768);
            probe.registers = registers;
            assert_eq!(check(&mut probe), Err(fault));
            assert_eq!(probe.elapsed, 0, "nothing measured for {fault:?}");
            assert_eq!((probe.started_at, probe.timer_at), (None, None));
            assert!(fault.reason().starts_with("boot clock: "));
        }
        // Bits outside the fields do not matter.
        let noisy = ClockRegisters {
            sckscr: 0xF8,
            sckdivcr: good.sckdivcr | 0x0000_0007,
            ofs1: good.ofs1 | 0xFFFF_8FFF,
        };
        assert_eq!(check_registers(noisy), Ok(()));
    }
}
