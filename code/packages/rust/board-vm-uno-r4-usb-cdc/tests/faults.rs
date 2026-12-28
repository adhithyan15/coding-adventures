//! # A TinyUSB stack that unplugs, stalls and lies
//!
//! `FakeTinyUsb` implements the eight calls the adapter makes. Events are
//! keyed to the number of `poll` calls, which is how time passes for this
//! driver: "unplug at poll 3", "no transmit space until poll 5".
//!
//! ## One case that is not bounded
//!
//! `write_packet` waits for as long as the host stays connected and offers no
//! transmit space, and `read_byte` waits for as long as no byte arrives. Both
//! are blocking calls with no clock to give up with, so a host that keeps the
//! port open and stops reading holds the firmware in `write_packet`. These
//! tests cover the ways out (space returns, or the host disconnects) and do
//! not claim a timeout that does not exist.
//!
//! "Control" names the change that makes a test fail.

use board_vm_link_faults::SeededRng;
use board_vm_uno_r4_usb_cdc::{TinyUsbCdcApi, UnoR4UsbCdcError, UnoR4WifiSerialUsbCdc};
use board_vm_usb_cdc::BlockingUsbCdc;

const SEED: u64 = 0xB0A2_0524_0000_0001;

struct FakeTinyUsb {
    polls: usize,
    disconnect_at: usize,
    reconnect_at: usize,
    /// Polls before this offer no transmit space and no received data.
    ready_at: usize,
    input: std::collections::VecDeque<u8>,
    /// `read` returns nothing this many times although data is available.
    empty_reads: usize,
    window: usize,
    /// What `write` claims to have taken, when it lies.
    write_claims: Option<usize>,
    output: Vec<u8>,
    flushes: usize,
}

impl Default for FakeTinyUsb {
    fn default() -> Self {
        Self {
            polls: 0,
            disconnect_at: usize::MAX,
            reconnect_at: usize::MAX,
            ready_at: 0,
            input: Default::default(),
            empty_reads: 0,
            window: 64,
            write_claims: None,
            output: Vec::new(),
            flushes: 0,
        }
    }
}

impl FakeTinyUsb {
    fn ready(&self) -> bool {
        self.polls >= self.ready_at
    }
}

impl TinyUsbCdcApi for FakeTinyUsb {
    fn poll(&mut self) {
        self.polls += 1;
        assert!(self.polls < 100_000, "the driver is spinning for ever");
    }

    fn connected(&self) -> bool {
        self.polls < self.disconnect_at || self.polls >= self.reconnect_at
    }

    fn available(&self) -> usize {
        if self.ready() {
            self.input.len()
        } else {
            0
        }
    }

    fn read(&mut self, bytes: &mut [u8]) -> usize {
        if self.empty_reads > 0 {
            self.empty_reads -= 1;
            return 0;
        }
        match self.input.pop_front() {
            Some(byte) => {
                bytes[0] = byte;
                1
            }
            None => 0,
        }
    }

    fn write_available(&self) -> usize {
        if self.ready() {
            self.window
        } else {
            0
        }
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        if let Some(claim) = self.write_claims.take() {
            return claim;
        }
        let take = bytes.len().min(self.window);
        self.output.extend_from_slice(&bytes[..take]);
        take
    }

    fn flush(&mut self) {
        self.flushes += 1;
    }
}

fn started(api: FakeTinyUsb) -> UnoR4WifiSerialUsbCdc<FakeTinyUsb> {
    UnoR4WifiSerialUsbCdc::started(api)
}

/// Control: remove the `connected` check in `read_byte` (the fake then reports
/// the spin).
#[test]
fn a_disconnect_during_a_read_is_typed_and_a_reconnect_recovers() {
    let mut cdc = started(FakeTinyUsb {
        disconnect_at: 4,
        reconnect_at: 6,
        ready_at: 100,
        ..Default::default()
    });
    assert_eq!(cdc.read_byte(), Err(UnoR4UsbCdcError::NotConnected));
    assert_eq!(cdc.try_read_byte(), Err(UnoR4UsbCdcError::NotConnected));
    cdc.api_mut().ready_at = 0;
    cdc.api_mut().input.push_back(9);
    assert_eq!(cdc.read_byte(), Ok(9));
}

/// Control: remove the `connected` check in `write_packet`.
#[test]
fn a_disconnect_during_a_write_is_typed_and_a_reconnect_recovers() {
    let mut cdc = started(FakeTinyUsb {
        window: 2,
        disconnect_at: 3,
        ..Default::default()
    });
    assert_eq!(
        cdc.write_packet(&[1, 2, 3, 4, 5, 6]),
        Err(UnoR4UsbCdcError::NotConnected)
    );
    assert_eq!(cdc.api().output, [1, 2, 3, 4]);
    cdc.api_mut().reconnect_at = 0;
    cdc.write_packet(&[7]).unwrap();
    assert_eq!(cdc.api().output, [1, 2, 3, 4, 7]);
}

/// The same wait while the port is full: unplugging is the way out.
///
/// Control: remove the `connected` check in `write_packet`.
#[test]
fn a_full_transmit_buffer_waits_for_space_or_disconnect() {
    let mut cdc = started(FakeTinyUsb {
        ready_at: 500,
        ..Default::default()
    });
    cdc.write_packet(&[1, 2]).unwrap();
    assert_eq!(cdc.api().output, [1, 2]);
    assert!(cdc.api().flushes >= 499, "a full buffer must be flushed");

    let mut cdc = started(FakeTinyUsb {
        ready_at: usize::MAX,
        disconnect_at: 500,
        ..Default::default()
    });
    assert_eq!(
        cdc.write_packet(&[1]),
        Err(UnoR4UsbCdcError::NotConnected)
    );
}

/// `write` taking nothing, or claiming more than it was offered.
///
/// Control: remove `written == 0 || written > write_len`.
#[test]
fn a_write_that_makes_no_sense_is_a_stall_not_a_panic() {
    for claim in [0, 65, usize::MAX] {
        let mut cdc = started(FakeTinyUsb {
            write_claims: Some(claim),
            ..Default::default()
        });
        assert_eq!(
            cdc.write_packet(&[1, 2, 3]),
            Err(UnoR4UsbCdcError::WriteStalled),
            "claim {claim}"
        );
        cdc.write_packet(&[4]).unwrap();
        assert_eq!(cdc.api().output, [4]);
    }
}

/// Control: return `Ok(byte[0])` without checking what `read` returned.
#[test]
fn an_empty_read_is_not_a_byte() {
    let mut cdc = started(FakeTinyUsb {
        input: [3].into(),
        empty_reads: 2,
        ..Default::default()
    });
    assert_eq!(cdc.try_read_byte(), Ok(None));
    assert_eq!(cdc.read_byte(), Ok(3));
}

/// Wrong state and bad input from above.
///
/// Control: remove `ensure_started` from any of the four calls.
#[test]
fn use_before_begin_after_end_and_oversized_packets_are_refused() {
    let mut cdc = UnoR4WifiSerialUsbCdc::new(FakeTinyUsb::default());
    for round in ["before begin", "after end"] {
        let not_started = Err(UnoR4UsbCdcError::NotStarted);
        assert_eq!(cdc.read_byte().map(|_| ()), not_started, "{round}");
        assert_eq!(cdc.try_read_byte().map(|_| ()), not_started, "{round}");
        assert_eq!(cdc.write_packet(&[1]), not_started, "{round}");
        assert_eq!(cdc.flush(), not_started, "{round}");
        assert!(cdc.api().output.is_empty());
        cdc.begin();
        cdc.end();
        cdc.end(); // ending twice is harmless
    }
    cdc.begin();
    assert_eq!(
        cdc.write_packet(&[0; 65]),
        Err(UnoR4UsbCdcError::PacketTooLarge)
    );
    assert!(cdc.api().output.is_empty());
    assert_eq!(cdc.write_packet(&[]), Ok(()));
}

/// Random transmit windows and slow starts never lose, repeat or reorder a
/// byte.
///
/// Control: advance `offset` by `write_len` instead of `written`, or by one
/// too many.
#[test]
fn any_window_schedule_preserves_the_bytes() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let mut cdc = started(FakeTinyUsb {
            window: 1 + rng.below(70),
            ready_at: rng.below(20),
            ..Default::default()
        });
        let len = rng.below(300);
        let bytes = rng.bytes(len);
        cdc.write_all(&bytes).unwrap();
        assert_eq!(cdc.api().output, bytes, "seed {seed:#x}");
    }
}
