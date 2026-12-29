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
//! | `SCKDIVCR.PCKB`    | 1       | half of it: I2C and most peripherals   |
//! | `SCKDIVCR.PCKC`    | 0       | the ADC's conversion timing            |
//! | `SCKDIVCR.PCKD`    | 0       | the PWM timers                         |
//! | `SCKDIVCR.FCK`     | 1       | the flash interface at half            |
//! | `OFS1.HOCOFRQ1`    | 4       | HOCO is 48 MHz                         |
//!
//! These are what the Arduino core's `bsp_clock_cfg.h` configures. The
//! images do not run its clock setup, so they rely on the bootloader having
//! left the same.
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
//! LOCO is the coarse one: within +-15% (27.8528 to 37.6832 kHz) against
//! HOCO's +-2% or better (RA4M1 hardware manual, R01UH0887EJ0110 Rev.1.10,
//! Table 48.22 pp.1340-1341; user trimming, `LOCOUTCR` and `HOCOUTCR`, is
//! assumed untouched). A good board can therefore read
//!
//! ```text
//!   48 MHz * 0.98 / 1.15 = 40.9 MHz   to   48 MHz * 1.02 / 0.85 = 57.6 MHz
//! ```
//!
//! [`MIN_HZ`] and [`MAX_HZ`] are those two ends widened by
//! [`MARGIN_PERMILLE`], 4%: 39.3 to 59.9 MHz. It catches a wrong source or
//! divider (8, 16, 24 or 32 MHz). It cannot separate 48 from 64 MHz, which
//! differ only in the frequency selection that question 1 reads exactly.
//! Neither question says how accurate HOCO is to better than LOCO; that is
//! measured against a host by BVM26's hardware check.
//!
//! ## An unfit board blinks
//!
//! The link may be dead at a wrong clock, so the LED says it too
//! ([`fault_led_lit`]): five short flashes, then dark, every 2.5 s of the
//! board's own (possibly wrong) time. A steady LED means the cycle counter
//! is not moving.

/// LOCO's nominal frequency.
pub const REFERENCE_HZ: u32 = 32_768;
/// The shortest window measured, in reference ticks: about 10 ms.
pub const WINDOW_TICKS: u16 = 328;
/// Polls of the reference without a tick before it is called stopped. A tick
/// is 30 us; a poll is at least a cycle, so this is over 2 ms at 48 MHz.
pub const POLL_LIMIT: u32 = 100_000;
/// The wait after starting LOCO: 1 ms at 48 MHz. Its stabilisation time is
/// 100 us at most (Table 48.22 p.1340), so this is ten times that.
pub const STABILISE_CYCLES: u32 = 48_000;
/// What the CPU should run at.
pub const NOMINAL_HZ: u32 = 48_000_000;
/// The oscillators' accuracies, in thousandths (Table 48.22 pp.1340-1341).
pub const HOCO_TOLERANCE_PERMILLE: u32 = 20;
pub const LOCO_TOLERANCE_PERMILLE: u32 = 150;
/// Room beyond the worst a good board can read.
pub const MARGIN_PERMILLE: u32 = 40;

/// `hz * numerator / denominator`, without overflow on the way.
const fn scaled(hz: u32, numerator: u32, denominator: u32) -> u32 {
    (hz as u64 * numerator as u64 / denominator as u64) as u32
}

/// The lowest frequency accepted: HOCO slow, LOCO fast, less the margin.
pub const MIN_HZ: u32 = scaled(
    scaled(
        NOMINAL_HZ,
        1000 - HOCO_TOLERANCE_PERMILLE,
        1000 + LOCO_TOLERANCE_PERMILLE,
    ),
    1000 - MARGIN_PERMILLE,
    1000,
);
/// The highest: HOCO fast, LOCO slow, plus the margin.
pub const MAX_HZ: u32 = scaled(
    scaled(
        NOMINAL_HZ,
        1000 + HOCO_TOLERANCE_PERMILLE,
        1000 - LOCO_TOLERANCE_PERMILLE,
    ),
    1000 + MARGIN_PERMILLE,
    1000,
);

/// Whether the fault blink's LED is lit `ms` into the board's time.
pub const fn fault_led_lit(ms: u32) -> bool {
    let phase = ms % 2_500;
    phase < 1_000 && phase % 200 < 100
}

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
        sckdivcr: (1 << 28) | (1 << 8),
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

/// One field of the clock selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockField {
    Source,
    Ick,
    Pcka,
    Pckb,
    Pckc,
    Pckd,
    Fck,
    HocoFrequency,
}

/// The eight messages a field can give, one for each value three bits hold.
/// Built at compile time: the board has nothing to format with, and the host
/// is told both what was read and what was expected.
macro_rules! reasons {
    ($field:literal, $expected:literal) => {
        reasons!(@ $field, $expected, "0" "1" "2" "3" "4" "5" "6" "7")
    };
    (@ $field:literal, $expected:literal, $($read:literal)*) => {
        [$(concat!("boot clock: ", $field, " is ", $read, ", expected ", $expected)),*]
    };
}

impl ClockField {
    pub const ALL: [Self; 8] = [
        Self::Source,
        Self::Ick,
        Self::Pcka,
        Self::Pckb,
        Self::Pckc,
        Self::Pckd,
        Self::Fck,
        Self::HocoFrequency,
    ];

    /// The field's three bits as read.
    pub const fn read(self, registers: ClockRegisters) -> u8 {
        let value = match self {
            Self::Source => registers.sckscr as u32,
            Self::Ick => registers.sckdivcr >> 24,
            Self::Pcka => registers.sckdivcr >> 12,
            Self::Pckb => registers.sckdivcr >> 8,
            Self::Pckc => registers.sckdivcr >> 4,
            Self::Pckd => registers.sckdivcr,
            Self::Fck => registers.sckdivcr >> 28,
            Self::HocoFrequency => registers.ofs1 >> 12,
        };
        (value & 0b111) as u8
    }

    pub const fn expected(self) -> u8 {
        self.read(ClockRegisters::EXPECTED)
    }

    const fn reason(self, read: u8) -> &'static str {
        let table = match self {
            Self::Source => reasons!("SCKSCR.CKSEL", "0"),
            Self::Ick => reasons!("SCKDIVCR.ICK", "0"),
            Self::Pcka => reasons!("SCKDIVCR.PCKA", "0"),
            Self::Pckb => reasons!("SCKDIVCR.PCKB", "1"),
            Self::Pckc => reasons!("SCKDIVCR.PCKC", "0"),
            Self::Pckd => reasons!("SCKDIVCR.PCKD", "0"),
            Self::Fck => reasons!("SCKDIVCR.FCK", "1"),
            Self::HocoFrequency => reasons!("OFS1.HOCOFRQ1", "4"),
        };
        table[(read & 0b111) as usize]
    }
}

/// Why the VM must not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootClockFault {
    /// A field of the selection is not what the images assume.
    Selection {
        field: ClockField,
        read: u8,
    },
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
            Self::Selection { field, read } => field.reason(read),
            Self::ReferenceStopped => "boot clock: reference oscillator is stopped",
            Self::CounterStopped => "boot clock: cycle counter is stopped",
            Self::Frequency { .. } => "boot clock: CPU frequency is out of tolerance",
        }
    }
}

/// Question 1: the selection, field by field; the first that differs.
pub fn check_registers(registers: ClockRegisters) -> Result<(), BootClockFault> {
    for field in ClockField::ALL {
        let read = field.read(registers);
        if read != field.expected() {
            return Err(BootClockFault::Selection { field, read });
        }
    }
    Ok(())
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
        /// In thousandths of a hertz, so the tolerance corners are exact.
        reference_mhz: u64,
        /// How far into a tick the reference already is, in thousandths.
        phase: u64,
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
            reference_mhz: reference_hz * 1000,
            phase: 0,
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
                (self.elapsed * self.reference_mhz + self.phase * self.cpu_hz)
                    / (self.cpu_hz * 1000)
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

    /// Every corner of HOCO's and LOCO's tolerances on a good board, with
    /// LOCO at exactly 32 768 Hz less and more 15%.
    #[test]
    fn a_48_mhz_cpu_passes_at_every_corner_of_both_tolerances() {
        for cpu_hz in [47_040_000u64, 48_000_000, 48_960_000] {
            for reference_mhz in [27_852_800u64, 32_768_000, 37_683_200] {
                let mut probe = fake(cpu_hz, 0);
                probe.reference_mhz = reference_mhz;
                let hz = check(&mut probe).unwrap();
                let apparent = cpu_hz * u64::from(REFERENCE_HZ) * 1000 / reference_mhz;
                assert!(close(hz, apparent), "{cpu_hz} {reference_mhz}: {hz}");
            }
        }
    }

    /// The bounds hold both extremes with room to spare.
    #[test]
    fn the_bounds_leave_a_margin_beyond_the_worst_good_board() {
        let slowest = 48_000_000u64 * 980 / 1150;
        let fastest = 48_000_000u64 * 1020 / 850;
        assert_eq!(fastest, 57_600_000);
        assert!(u64::from(MIN_HZ) < slowest * 97 / 100);
        assert!(u64::from(MAX_HZ) > fastest * 103 / 100);
        assert_eq!((MIN_HZ, MAX_HZ), (39_268_173, 59_904_000));
    }

    /// The window starts on a tick edge, wherever in a tick the check began.
    /// Starting it at the first reading would be out by up to a tick, 0.3%.
    #[test]
    fn the_window_is_aligned_to_a_tick_edge() {
        for phase in [0, 50, 500, 950] {
            let mut probe = fake(48_000_000, 32_768);
            probe.phase = phase;
            let hz = check(&mut probe).unwrap();
            assert!(
                u64::from(hz).abs_diff(48_000_000) < 48_000_000 / 2000,
                "{phase}: {hz}"
            );
        }
    }

    #[test]
    fn a_wrong_clock_with_plausible_registers_is_out_of_tolerance() {
        for cpu_hz in [
            8_000_000u64,
            16_000_000,
            24_000_000,
            32_000_000,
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
            (MIN_HZ - 100_000, false),
            (MIN_HZ + 100_000, true),
            (MAX_HZ - 100_000, true),
            (MAX_HZ + 100_000, false),
        ] {
            let result = check(&mut fake(u64::from(cpu_hz), 32_768));
            assert_eq!(result.is_ok(), passes, "{cpu_hz}");
        }
    }

    #[test]
    fn the_fault_blink_is_five_flashes_then_dark() {
        let lit: std::vec::Vec<bool> = (0..5_000).map(fault_led_lit).collect();
        for period in lit.chunks(2_500) {
            let flashes = period.windows(2).filter(|w| !w[0] && w[1]).count();
            // The first flash starts with the period.
            assert_eq!(flashes + usize::from(period[0]), 5);
            assert!(period[1_000..].iter().all(|lit| !lit));
        }
        assert_eq!(lit[..2_500], lit[2_500..]);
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

    /// Every value of every field: all but the expected one is refused,
    /// before anything is measured, naming what was read and expected.
    #[test]
    fn each_wrong_selection_is_named_before_anything_is_measured() {
        let good = ClockRegisters::EXPECTED;
        let with = |field: ClockField, value: u8| {
            let set =
                |word: u32, shift: u32| (word & !(0b111 << shift)) | (u32::from(value) << shift);
            let divider = |shift| ClockRegisters {
                sckdivcr: set(good.sckdivcr, shift),
                ..good
            };
            match field {
                ClockField::Source => ClockRegisters {
                    sckscr: value,
                    ..good
                },
                ClockField::Ick => divider(24),
                ClockField::Pcka => divider(12),
                ClockField::Pckb => divider(8),
                ClockField::Pckc => divider(4),
                ClockField::Pckd => divider(0),
                ClockField::Fck => divider(28),
                ClockField::HocoFrequency => ClockRegisters {
                    ofs1: set(good.ofs1, 12),
                    ..good
                },
            }
        };
        let mut messages = std::collections::BTreeSet::new();
        for field in ClockField::ALL {
            for read in (0..8).filter(|&read| read != field.expected()) {
                let mut probe = fake(48_000_000, 32_768);
                probe.registers = with(field, read);
                let fault = BootClockFault::Selection { field, read };
                assert_eq!(check(&mut probe), Err(fault));
                assert_eq!(probe.elapsed, 0, "nothing measured for {fault:?}");
                assert_eq!((probe.started_at, probe.timer_at), (None, None));
                let reason = fault.reason();
                assert!(reason.starts_with("boot clock: S") || reason.contains("OFS1"));
                let ends = std::format!(" is {read}, expected {}", field.expected());
                assert!(reason.ends_with(&ends), "{reason}");
                assert!(messages.insert(reason), "{reason}");
            }
        }
        // Bits outside the fields do not matter.
        let noisy = ClockRegisters {
            sckscr: 0xF8,
            sckdivcr: good.sckdivcr | 0x000F_0000,
            ofs1: good.ofs1 | 0xFFFF_8FFF,
        };
        assert_eq!(check_registers(noisy), Ok(()));
    }
}
