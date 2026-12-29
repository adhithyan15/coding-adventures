#![no_std]

use board_vm_uart::{BlockingUart, DataBits, Parity, StopBits, UartConfig};

pub const UNO_R4_WIFI_SERIAL_BAUD_RATE: u32 = 115_200;
pub const UNO_R4_WIFI_SERIAL_TX_PIN: u8 = 22;
pub const UNO_R4_WIFI_SERIAL_RX_PIN: u8 = 23;
pub const UNO_R4_WIFI_SCI_CHANNEL: u8 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnoR4UartError {
    UnsupportedConfig,
    UnsupportedTarget,
    Overrun,
    Framing,
    Parity,
    /// The SCI did not become ready within the wait limit: no byte arrived
    /// (a read), or the transmitter never freed (a write or a flush, which
    /// means the SCI is stopped or broken).
    Timeout,
}

// ---------------------------------------------------------------------------
// How long a wait may last
// ---------------------------------------------------------------------------
//
// A program's `uart.read` is one HAL call, and BVM03 bounds a capability call
// by `T`, "the longest any single HAL call of a board may block", which each
// port must state. A read that spins until a byte arrives has no `T`: with
// nothing on the line the board never comes back to its host, so `STOP` and
// `RESET_VM` are never served and every output stays driven.
//
// The limit starts from the figure the Arduino core's `Wire` library uses
// for a missing I2C device, `WIRE_DEFAULT_TIMEOUT_US`, 100 000 us.
//
// This crate has no clock (the Uno R4 firmware's `micros()` is a call
// counter, which also makes `Wire`'s own timeout 100 000 laps of its loop,
// not 100 ms), so the limit is a number of status polls. One poll is a load
// from the SCI's status register plus tests and a branch, which is at least
// one CPU cycle, so
//
//     polls = limit_us * clock_hz / 1 000 000
//
// waits *at least* the limit: at 48 MHz, 4 800 000 polls are 100 ms when
// every poll takes one cycle. A real poll takes longer. In the release
// build the read loop is 12 instructions, one a load across the RA4M1's
// peripheral bus, roughly 20 to 30 cycles, so a read gives up after at most
// about 3 s; the write and flush loops are about 4 instructions a poll, at
// most about 1 s. Those cycle counts are estimates from the disassembly;
// the real figures are a hardware measurement (BVM27's W13). What matters
// for safety is that the wait is finite; what matters for a working read is
// that it is never shorter than 100 ms.
//
// A byte at 115 200 8N1 takes 10 bits / 115 200 = 87 us, so a transmitter
// that has not freed after 100 ms is stopped or broken, not busy.

/// The RA4M1's CPU clock on the Uno R4 (the `F_CPU` the core is built with).
pub const UNO_R4_CPU_CLOCK_HZ: u32 = 48_000_000;

/// The shortest a UART wait lasts before it gives up, nominally: `Wire`'s
/// `WIRE_DEFAULT_TIMEOUT_US`. Counted in polls of at least one cycle, the
/// real wait is longer (at most about 3 s for a read; see above).
pub const UNO_R4_UART_WAIT_LIMIT_US: u32 = 100_000;

/// [`UNO_R4_UART_WAIT_LIMIT_US`] as status polls at [`UNO_R4_CPU_CLOCK_HZ`].
pub const UNO_R4_UART_WAIT_POLLS: u32 = polls_for(UNO_R4_UART_WAIT_LIMIT_US, UNO_R4_CPU_CLOCK_HZ);

/// The number of one-cycle-or-longer polls that last at least `limit_us`
/// at `clock_hz`, saturating at `u32::MAX`, and never zero (a wait of zero
/// polls would refuse a byte already waiting).
pub const fn polls_for(limit_us: u32, clock_hz: u32) -> u32 {
    let polls = limit_us as u64 * clock_hz as u64 / 1_000_000;
    if polls == 0 {
        1
    } else if polls > u32::MAX as u64 {
        u32::MAX
    } else {
        polls as u32
    }
}

/// How long [`receive`] waits for a byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// Until one arrives. Only for the host transport: a board waiting for
    /// its host is idle, and `STOP` and `RESET_VM` are among the bytes it
    /// waits for, so nothing is held hostage.
    Forever,
    /// At most this many status polls, then [`UnoR4UartError::Timeout`].
    /// Every wait a program can cause uses this.
    Polls(u32),
}

/// The four things the wait logic needs from an SCI channel. The board
/// implements it with volatile register accesses; a test implements it with
/// a fake whose status never becomes ready.
pub trait SciRegisters {
    /// The serial status register (SSR).
    fn status(&mut self) -> u8;
    /// Write back `status` with its error flags cleared.
    fn clear_errors(&mut self, status: u8);
    /// The received byte (RDR).
    fn read_data(&mut self) -> u8;
    /// Queue a byte to send (TDR).
    fn write_data(&mut self, byte: u8);
}

/// The SCI status bits (RA4M1 hardware manual, SSR in asynchronous mode).
pub const SSR_TEND: u8 = 1 << 2;
pub const SSR_PER: u8 = 1 << 3;
pub const SSR_FER: u8 = 1 << 4;
pub const SSR_ORER: u8 = 1 << 5;
pub const SSR_RDRF: u8 = 1 << 6;
pub const SSR_TDRE: u8 = 1 << 7;

/// What the board writes back to SSR to clear a line error: the status it
/// read with the three error flags off and every other bit as it was.  It is
/// here, not in the register implementation, so the host tests can check it.
pub const fn status_without_errors(status: u8) -> u8 {
    status & !(SSR_PER | SSR_FER | SSR_ORER)
}

/// Wait for a received byte. A line error is reported (and its flag
/// cleared) before a byte is taken:
///
/// | status seen      | answer                        |
/// |------------------|-------------------------------|
/// | ORER             | `Overrun`                     |
/// | FER              | `Framing`                     |
/// | PER              | `Parity`                      |
/// | RDRF             | the byte                      |
/// | none, polls left | poll again                    |
/// | none, none left  | `Timeout`                     |
pub fn receive<R: SciRegisters>(registers: &mut R, wait: Wait) -> Result<u8, UnoR4UartError> {
    let mut polls_left = match wait {
        Wait::Forever => None,
        // At least one look: zero polls would refuse a byte already waiting.
        Wait::Polls(polls) => Some(polls.max(1)),
    };
    loop {
        let status = registers.status();
        if status & SSR_ORER != 0 {
            registers.clear_errors(status);
            return Err(UnoR4UartError::Overrun);
        }
        if status & SSR_FER != 0 {
            registers.clear_errors(status);
            return Err(UnoR4UartError::Framing);
        }
        if status & SSR_PER != 0 {
            registers.clear_errors(status);
            return Err(UnoR4UartError::Parity);
        }
        if status & SSR_RDRF != 0 {
            return Ok(registers.read_data());
        }
        if let Some(left) = polls_left.as_mut() {
            *left -= 1;
            if *left == 0 {
                return Err(UnoR4UartError::Timeout);
            }
        }
        core::hint::spin_loop();
    }
}

/// Poll `status` until `ready` is set, at most `polls` times (at least
/// once).
fn wait_for<R: SciRegisters>(
    registers: &mut R,
    ready: u8,
    polls: u32,
) -> Result<(), UnoR4UartError> {
    for _ in 0..polls.max(1) {
        if registers.status() & ready != 0 {
            return Ok(());
        }
        core::hint::spin_loop();
    }
    Err(UnoR4UartError::Timeout)
}

/// Send one byte once the transmit buffer is free (TDRE), waiting at most
/// `polls` polls for it.
pub fn transmit<R: SciRegisters>(
    registers: &mut R,
    byte: u8,
    polls: u32,
) -> Result<(), UnoR4UartError> {
    wait_for(registers, SSR_TDRE, polls)?;
    registers.write_data(byte);
    Ok(())
}

/// Wait, at most `polls` polls, until the last byte has left the wire
/// (TEND).
pub fn drain<R: SciRegisters>(registers: &mut R, polls: u32) -> Result<(), UnoR4UartError> {
    wait_for(registers, SSR_TEND, polls)
}

pub struct UnoR4WifiSerialUart {
    _private: (),
}

impl UnoR4WifiSerialUart {
    pub fn new() -> Result<Self, UnoR4UartError> {
        Self::with_config(UartConfig::new(UNO_R4_WIFI_SERIAL_BAUD_RATE))
    }

    pub fn with_config(config: UartConfig) -> Result<Self, UnoR4UartError> {
        if !is_supported_config(config) {
            return Err(UnoR4UartError::UnsupportedConfig);
        }
        #[cfg(target_arch = "arm")]
        unsafe {
            registers::configure_sci9_115200_8n1();
            Ok(Self { _private: () })
        }

        #[cfg(not(target_arch = "arm"))]
        {
            Err(UnoR4UartError::UnsupportedTarget)
        }
    }
}

#[cfg(target_arch = "arm")]
impl Default for UnoR4WifiSerialUart {
    fn default() -> Self {
        Self::new().expect("default Uno R4 WiFi UART config is supported")
    }
}

impl UnoR4WifiSerialUart {
    /// Read one byte for a program (`uart.read`), waiting at most the port's
    /// limit, [`UNO_R4_UART_WAIT_LIMIT_US`], then answering
    /// [`UnoR4UartError::Timeout`], so the board comes back to its host.
    pub fn read_byte_within_limit(&mut self) -> Result<u8, UnoR4UartError> {
        self.receive(Wait::Polls(UNO_R4_UART_WAIT_POLLS))
    }

    fn receive(&mut self, wait: Wait) -> Result<u8, UnoR4UartError> {
        #[cfg(target_arch = "arm")]
        {
            receive(&mut registers::Sci9, wait)
        }

        #[cfg(not(target_arch = "arm"))]
        {
            let _ = wait;
            Err(UnoR4UartError::UnsupportedTarget)
        }
    }
}

/// The byte-stream view the host transport uses. Its `read_byte` waits for
/// ever ([`Wait::Forever`]): that is the board idling for its host. Writes
/// and flushes wait at most the port's limit, as for a program.
impl BlockingUart for UnoR4WifiSerialUart {
    type Error = UnoR4UartError;

    fn read_byte(&mut self) -> Result<u8, Self::Error> {
        self.receive(Wait::Forever)
    }

    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        #[cfg(target_arch = "arm")]
        {
            transmit(&mut registers::Sci9, byte, UNO_R4_UART_WAIT_POLLS)
        }

        #[cfg(not(target_arch = "arm"))]
        {
            let _ = byte;
            Err(UnoR4UartError::UnsupportedTarget)
        }
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        #[cfg(target_arch = "arm")]
        {
            drain(&mut registers::Sci9, UNO_R4_UART_WAIT_POLLS)
        }

        #[cfg(not(target_arch = "arm"))]
        {
            Err(UnoR4UartError::UnsupportedTarget)
        }
    }
}

/// Stop SCI9 and return D22 (P109) and D23 (P110) to the safe state: input,
/// no pull, no peripheral (BVM22, "Run-time faults and release"). These two
/// pins are not in the Arduino pin table the board's C++ bridge keeps (it
/// holds only the header, D0 to D19), so they are released here, by the same
/// registers `with_config` set, and not through the bridge. Harmless on a
/// UART never configured. The SCI module is stopped too; `with_config`
/// starts it again.
pub fn release_serial_pins() -> Result<(), UnoR4UartError> {
    #[cfg(target_arch = "arm")]
    {
        unsafe {
            registers::release_sci9();
        }
        Ok(())
    }

    #[cfg(not(target_arch = "arm"))]
    {
        Err(UnoR4UartError::UnsupportedTarget)
    }
}

pub const fn is_supported_config(config: UartConfig) -> bool {
    config.baud_rate == UNO_R4_WIFI_SERIAL_BAUD_RATE
        && matches!(config.data_bits, DataBits::Eight)
        && matches!(config.parity, Parity::None)
        && matches!(config.stop_bits, StopBits::One)
}

#[cfg(target_arch = "arm")]
mod registers {
    use core::ptr::{read_volatile, write_volatile};

    use super::{status_without_errors, SciRegisters};

    const MSTPCRB: *mut u32 = 0x4004_7000 as *mut u32;
    const SCI9_BASE: usize = 0x4007_0120;
    const SCI9_SMR: *mut u8 = SCI9_BASE as *mut u8;
    const SCI9_BRR: *mut u8 = (SCI9_BASE + 0x01) as *mut u8;
    const SCI9_SCR: *mut u8 = (SCI9_BASE + 0x02) as *mut u8;
    const SCI9_TDR: *mut u8 = (SCI9_BASE + 0x03) as *mut u8;
    const SCI9_SSR: *mut u8 = (SCI9_BASE + 0x04) as *mut u8;
    const SCI9_RDR: *const u8 = (SCI9_BASE + 0x05) as *const u8;
    const SCI9_SCMR: *mut u8 = (SCI9_BASE + 0x06) as *mut u8;
    const SCI9_SEMR: *mut u8 = (SCI9_BASE + 0x07) as *mut u8;
    const SCI9_MDDR: *mut u8 = (SCI9_BASE + 0x12) as *mut u8;

    const PMISC_PWPR: *mut u8 = 0x4004_0D03 as *mut u8;
    const PFS_P109: *mut u32 = 0x4004_0864 as *mut u32;
    const PFS_P110: *mut u32 = 0x4004_0868 as *mut u32;

    const MSTPB22_SCI9_STOP: u32 = 1 << 22;
    const PWPR_B0WI: u8 = 1 << 7;
    const PWPR_PFSWE: u8 = 1 << 6;
    const PFS_PERIPHERAL_PIN: u32 = 1 << 16;
    const PFS_SCI1_3_5_7_9: u32 = 0x05 << 24;
    const SCI9_PFS: u32 = PFS_PERIPHERAL_PIN | PFS_SCI1_3_5_7_9;

    const SCMR_RESET_ASYNC: u8 = 0xF2;
    const SCR_TE_RE: u8 = (1 << 5) | (1 << 4);

    /// SCI9's registers, read and written in place.
    pub struct Sci9;

    impl SciRegisters for Sci9 {
        fn status(&mut self) -> u8 {
            unsafe { read_volatile(SCI9_SSR) }
        }
        fn clear_errors(&mut self, status: u8) {
            unsafe { write_volatile(SCI9_SSR, status_without_errors(status)) }
        }
        fn read_data(&mut self) -> u8 {
            unsafe { read_volatile(SCI9_RDR) }
        }
        fn write_data(&mut self, byte: u8) {
            unsafe { write_volatile(SCI9_TDR, byte) }
        }
    }

    pub unsafe fn configure_sci9_115200_8n1() {
        let mstpcrb = read_volatile(MSTPCRB);
        write_volatile(MSTPCRB, mstpcrb & !MSTPB22_SCI9_STOP);
        let _ = read_volatile(MSTPCRB);

        enable_pfs_writes();
        write_volatile(PFS_P109, SCI9_PFS);
        write_volatile(PFS_P110, SCI9_PFS);
        disable_pfs_writes();

        write_volatile(SCI9_SCR, 0);
        write_volatile(SCI9_SMR, 0);
        write_volatile(SCI9_SCMR, SCMR_RESET_ASYNC);
        write_volatile(SCI9_SEMR, 0);
        write_volatile(SCI9_MDDR, 0);
        write_volatile(SCI9_BRR, 12);
        write_volatile(SCI9_SSR, status_without_errors(read_volatile(SCI9_SSR)));
        write_volatile(SCI9_SCR, SCR_TE_RE);
    }

    /// Transmitter and receiver off, both pins to plain inputs (a PFS value
    /// of 0: input, no pull, no open drain, general-purpose I/O), then the
    /// module stopped.
    pub unsafe fn release_sci9() {
        write_volatile(SCI9_SCR, 0);

        enable_pfs_writes();
        write_volatile(PFS_P109, 0);
        write_volatile(PFS_P110, 0);
        disable_pfs_writes();

        let mstpcrb = read_volatile(MSTPCRB);
        write_volatile(MSTPCRB, mstpcrb | MSTPB22_SCI9_STOP);
    }

    unsafe fn enable_pfs_writes() {
        let mut pwpr = read_volatile(PMISC_PWPR);
        pwpr &= !PWPR_B0WI;
        write_volatile(PMISC_PWPR, pwpr);
        write_volatile(PMISC_PWPR, pwpr | PWPR_PFSWE);
    }

    unsafe fn disable_pfs_writes() {
        let mut pwpr = read_volatile(PMISC_PWPR);
        pwpr &= !PWPR_B0WI;
        write_volatile(PMISC_PWPR, pwpr);
        write_volatile(PMISC_PWPR, pwpr & !PWPR_PFSWE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_first_uno_r4_wifi_profile() {
        assert!(is_supported_config(UartConfig::new(115_200)));
        assert!(!is_supported_config(UartConfig::new(57_600)));
        assert!(!is_supported_config(
            UartConfig::new(115_200).data_bits(DataBits::Seven)
        ));
        assert!(!is_supported_config(
            UartConfig::new(115_200).parity(Parity::Even)
        ));
        assert!(!is_supported_config(
            UartConfig::new(115_200).stop_bits(StopBits::Two)
        ));
    }

    /// Off the board there are no registers to write: the release says so
    /// instead of claiming the pins are undriven.
    #[test]
    fn releasing_off_the_board_is_refused() {
        assert_eq!(
            release_serial_pins(),
            Err(UnoR4UartError::UnsupportedTarget)
        );
    }

    /// An SCI whose status is scripted: `ready_after` polls of nothing,
    /// then `then`; `None` never becomes ready. It counts every poll.
    struct FakeSci {
        ready_after: Option<u32>,
        then: u8,
        polls: u32,
        cleared: Option<u8>,
        sent: Option<u8>,
    }

    impl FakeSci {
        fn never_ready() -> Self {
            Self::ready_after(None, 0)
        }
        fn ready_after(ready_after: Option<u32>, then: u8) -> Self {
            Self {
                ready_after,
                then,
                polls: 0,
                cleared: None,
                sent: None,
            }
        }
    }

    impl SciRegisters for FakeSci {
        fn status(&mut self) -> u8 {
            self.polls += 1;
            match self.ready_after {
                Some(after) if self.polls > after => self.then,
                _ => 0,
            }
        }
        fn clear_errors(&mut self, status: u8) {
            self.cleared = Some(status);
        }
        fn read_data(&mut self) -> u8 {
            0x5A
        }
        fn write_data(&mut self, byte: u8) {
            self.sent = Some(byte);
        }
    }

    /// The limit is the port's I2C timeout in one-cycle polls at 48 MHz.
    #[test]
    fn the_wait_limit_is_derived_from_the_port() {
        assert_eq!(UNO_R4_UART_WAIT_POLLS, 4_800_000);
        assert_eq!(polls_for(1, 1_000_000), 1);
        assert_eq!(polls_for(0, 48_000_000), 1);
        assert_eq!(polls_for(u32::MAX, u32::MAX), u32::MAX);
    }

    /// Security round 2, item 2: with nothing arriving, a read for a
    /// program gives up after exactly its polls, at the real limit too.
    #[test]
    fn a_read_from_a_line_that_never_becomes_ready_times_out() {
        for polls in [1, 2, 1000, UNO_R4_UART_WAIT_POLLS] {
            let mut sci = FakeSci::never_ready();
            assert_eq!(
                receive(&mut sci, Wait::Polls(polls)),
                Err(UnoR4UartError::Timeout)
            );
            assert_eq!(sci.polls, polls);
        }
        // Zero polls still looks once.
        let mut sci = FakeSci::never_ready();
        assert_eq!(
            receive(&mut sci, Wait::Polls(0)),
            Err(UnoR4UartError::Timeout)
        );
        assert_eq!(sci.polls, 1);
    }

    #[test]
    fn a_write_or_flush_to_a_transmitter_that_never_frees_times_out() {
        let mut sci = FakeSci::never_ready();
        assert_eq!(
            transmit(&mut sci, 7, UNO_R4_UART_WAIT_POLLS),
            Err(UnoR4UartError::Timeout)
        );
        assert_eq!((sci.polls, sci.sent), (UNO_R4_UART_WAIT_POLLS, None));
        let mut sci = FakeSci::never_ready();
        assert_eq!(drain(&mut sci, 3), Err(UnoR4UartError::Timeout));
        assert_eq!(sci.polls, 3);
        let mut sci = FakeSci::never_ready();
        assert_eq!(drain(&mut sci, 0), Err(UnoR4UartError::Timeout));
        assert_eq!(sci.polls, 1);
    }

    /// A byte, a free transmitter or a drained line on the last allowed
    /// poll is still taken; one poll later is a timeout.
    #[test]
    fn readiness_on_the_last_poll_counts() {
        let mut sci = FakeSci::ready_after(Some(4), SSR_RDRF);
        assert_eq!(receive(&mut sci, Wait::Polls(5)), Ok(0x5A));
        let mut sci = FakeSci::ready_after(Some(5), SSR_RDRF);
        assert_eq!(
            receive(&mut sci, Wait::Polls(5)),
            Err(UnoR4UartError::Timeout)
        );
        let mut sci = FakeSci::ready_after(Some(4), SSR_TDRE);
        assert_eq!(transmit(&mut sci, 9, 5), Ok(()));
        assert_eq!(sci.sent, Some(9));
        let mut sci = FakeSci::ready_after(Some(4), SSR_TEND);
        assert_eq!(drain(&mut sci, 5), Ok(()));
        let mut sci = FakeSci::ready_after(Some(5), SSR_TEND);
        assert_eq!(drain(&mut sci, 5), Err(UnoR4UartError::Timeout));
    }

    /// The transport's wait has no limit: it takes the byte whenever it
    /// comes (here after far more polls than a program's limit).
    #[test]
    fn the_transport_waits_for_ever() {
        let mut sci = FakeSci::ready_after(Some(UNO_R4_UART_WAIT_POLLS + 10), SSR_RDRF);
        assert_eq!(receive(&mut sci, Wait::Forever), Ok(0x5A));
        assert_eq!(sci.polls, UNO_R4_UART_WAIT_POLLS + 11);
    }

    /// Line errors come before the byte, in a fixed order, and are cleared.
    #[test]
    fn line_errors_are_reported_and_cleared() {
        for (status, error) in [
            (SSR_ORER | SSR_FER | SSR_RDRF, UnoR4UartError::Overrun),
            (SSR_FER | SSR_PER | SSR_RDRF, UnoR4UartError::Framing),
            (SSR_PER | SSR_RDRF, UnoR4UartError::Parity),
        ] {
            let mut sci = FakeSci::ready_after(Some(0), status);
            assert_eq!(receive(&mut sci, Wait::Polls(1)), Err(error));
            assert_eq!(sci.cleared, Some(status));
        }
    }

    /// Off the board every operation is refused, never pretended.
    #[test]
    fn off_the_board_the_uart_is_refused() {
        assert_eq!(
            UnoR4WifiSerialUart::new().err(),
            Some(UnoR4UartError::UnsupportedTarget)
        );
        assert_eq!(
            UnoR4WifiSerialUart::with_config(UartConfig::new(9600)).err(),
            Some(UnoR4UartError::UnsupportedConfig)
        );
    }

    #[test]
    fn exposes_uno_r4_wifi_serial_route() {
        assert_eq!(UNO_R4_WIFI_SERIAL_TX_PIN, 22);
        assert_eq!(UNO_R4_WIFI_SERIAL_RX_PIN, 23);
        assert_eq!(UNO_R4_WIFI_SCI_CHANNEL, 9);
    }
}
