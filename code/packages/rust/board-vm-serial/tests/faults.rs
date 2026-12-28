//! # The serial transport against a fake port
//!
//! No serial device is touched. Byte faults come from a `FaultyStream`; the
//! open and bootloader-touch sequences run against `FakePort`, which records
//! every control operation and can fail any one of them.
//!
//! Framing faults are covered in depth by `board-vm-stream/tests/faults.rs`;
//! this file checks the serial failures: idle timeouts, an unplugged adapter,
//! a boot banner, a line stuck high or low, and a port that fails half way
//! through being opened.
//!
//! "Control" names the change that makes a test fail.

use std::cell::RefCell;
use std::io::ErrorKind;
use std::rc::Rc;
use std::time::Duration;

use board_vm_link_faults::{FaultyStream, SeededRng, Step, WriteStep};
use board_vm_protocol::{
    decode_frame, encode_frame, encode_wire_frame, Frame, MessageType, FLAG_IS_RESPONSE,
    FLAG_RESPONSE_REQUIRED,
};
use board_vm_serial::{
    touch_bootloader_with, BoardSerialTransport, SerialConfig, SerialControl,
    SerialTransportError,
};
use board_vm_stream::StreamTransportError;

const SEED: u64 = 0xB0A2_5E21_0000_0001;

fn raw(flags: u8, id: u16) -> Vec<u8> {
    let mut out = [0; 32];
    let len = encode_frame(
        &Frame {
            flags,
            message_type: MessageType::PING,
            request_id: id,
            payload: &[],
        },
        &mut out,
    )
    .unwrap();
    out[..len].to_vec()
}

fn reply(id: u16) -> Vec<u8> {
    let mut out = [0; 64];
    let len = encode_wire_frame(&raw(FLAG_IS_RESPONSE, id), &mut out).unwrap();
    out[..len].to_vec()
}

type Transport = BoardSerialTransport<FaultyStream, 96>;

fn exchange(transport: &mut Transport, id: u16) -> Result<Vec<u8>, StreamTransportError> {
    let mut out = [0; 80];
    match transport.exchange_raw_frame_checked(&raw(FLAG_RESPONSE_REQUIRED, id), &mut out) {
        Ok(len) => Ok(out[..len].to_vec()),
        Err(SerialTransportError::Stream(error)) => Err(error),
        Err(other) => panic!("{other:?}"),
    }
}

fn port_line(transport: &mut Transport) -> &mut FaultyStream {
    transport.stream_transport_mut().inner_mut()
}

/// Control: make `BoardSerialTransport::exchange_raw_frame_checked` skip the
/// send, or return `Ok(0)` on a stream error.
#[test]
fn port_failures_are_typed_and_the_next_exchange_recovers() {
    let faults = [
        ErrorKind::TimedOut,
        ErrorKind::BrokenPipe, // the adapter was unplugged
        ErrorKind::Other,      // what macOS reports for a vanished device
        ErrorKind::NotConnected,
    ];
    for kind in faults {
        let mut transport = Transport::from_stream(FaultyStream::new());
        port_line(&mut transport).push(Step::Data(reply(1)[..2].to_vec()));
        port_line(&mut transport).push(Step::Error(kind));
        assert_eq!(
            exchange(&mut transport, 1),
            Err(StreamTransportError::Io),
            "{kind:?}"
        );
        port_line(&mut transport).push(Step::Data(reply(1)[2..].to_vec()));
        port_line(&mut transport).push(Step::Data(reply(2)));
        assert_eq!(
            exchange(&mut transport, 2),
            Ok(raw(FLAG_IS_RESPONSE, 2)),
            "{kind:?}"
        );
    }
}

/// A board that resets prints text before it speaks the protocol. The text is
/// never accepted as a frame and costs at most the exchange it lands in.
///
/// Control: remove the `self.was_sent(..)` clause in `board-vm-stream`.
#[test]
fn a_boot_banner_costs_at_most_one_exchange() {
    let banner: &[u8] = b"ets Jul 29 2019 12:21:46\r\nrst:0x1 (POWERON_RESET)\r\n";
    for terminated in [false, true] {
        let mut transport = Transport::from_stream(FaultyStream::new());
        let mut bytes = banner.to_vec();
        if terminated {
            bytes.push(0);
        }
        bytes.extend(reply(1));
        port_line(&mut transport).push(Step::Data(bytes));
        let first = exchange(&mut transport, 1);
        assert!(
            first.as_ref().map_or(true, |bytes| decode_frame(bytes).is_err()),
            "banner accepted: {first:?}"
        );
        port_line(&mut transport).push(Step::Data(reply(2)));
        assert_eq!(exchange(&mut transport, 2), Ok(raw(FLAG_IS_RESPONSE, 2)));
    }
}

/// Control: remove the wire length bound, or the empty-frame bound.
#[test]
fn a_stuck_line_is_bounded_and_recovers() {
    for (level, expected) in [
        (0xFF, StreamTransportError::FrameTooLarge),
        (
            0x00,
            StreamTransportError::Protocol(board_vm_protocol::ProtocolError::InputTooShort),
        ),
    ] {
        let mut transport = Transport::from_stream(FaultyStream::new());
        port_line(&mut transport).push(Step::Stuck(level));
        for id in 1..=3 {
            assert_eq!(exchange(&mut transport, id), Err(expected), "{level:#x}");
        }
        *port_line(&mut transport) = FaultyStream::with_read(&[0]);
        port_line(&mut transport).push(Step::Data(reply(4)));
        assert_eq!(exchange(&mut transport, 4), Ok(raw(FLAG_IS_RESPONSE, 4)));
    }
}

/// A reply is already waiting, so only the write itself can report the fault.
///
/// Control: ignore the write result in `send_raw_frame`.
#[test]
fn a_write_to_an_unplugged_port_is_an_error() {
    let mut transport = Transport::from_stream(FaultyStream::with_read(&reply(1)));
    port_line(&mut transport).push_write(WriteStep::Error(ErrorKind::BrokenPipe));
    assert_eq!(exchange(&mut transport, 1), Err(StreamTransportError::Io));
}

// --- Opening and the bootloader touch -----------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Clear,
    Dtr(bool),
    Sleep(u64),
    Closed,
}

#[derive(Clone, Default)]
struct Journal {
    events: Rc<RefCell<Vec<Event>>>,
    /// Which control operation (counting from zero) fails.
    fail_at: Option<usize>,
}

impl Journal {
    fn control(&self, event: Event) -> Result<(), serialport::Error> {
        let index = self
            .events
            .borrow()
            .iter()
            .filter(|event| matches!(event, Event::Clear | Event::Dtr(_)))
            .count();
        self.events.borrow_mut().push(event);
        if self.fail_at == Some(index) {
            return Err(unplugged());
        }
        Ok(())
    }

    fn sleeper(&self) -> impl FnMut(Duration) {
        let events = self.events.clone();
        move |duration| {
            events
                .borrow_mut()
                .push(Event::Sleep(duration.as_millis() as u64))
        }
    }

    fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }
}

fn unplugged() -> serialport::Error {
    serialport::Error::new(serialport::ErrorKind::NoDevice, "unplugged")
}

struct FakePort(Journal);

impl SerialControl for FakePort {
    fn clear_buffers(&mut self) -> Result<(), serialport::Error> {
        self.0.control(Event::Clear)
    }

    fn set_dtr(&mut self, level: bool) -> Result<(), serialport::Error> {
        self.0.control(Event::Dtr(level))
    }
}

impl Drop for FakePort {
    fn drop(&mut self) {
        self.0.events.borrow_mut().push(Event::Closed);
    }
}

fn open(
    config: &SerialConfig,
    journal: &Journal,
) -> Result<BoardSerialTransport<FakePort, 96>, SerialTransportError> {
    BoardSerialTransport::open_with(
        config,
        |_| Ok(FakePort(journal.clone())),
        journal.sleeper(),
    )
}

/// Control: remove the second `clear_buffers` in `open_with`.
#[test]
fn open_clears_before_and_after_settling() {
    let config = SerialConfig::new("fake")
        .clear_on_open(true)
        .settle_on_open(Duration::from_millis(30));
    let journal = Journal::default();
    let transport = open(&config, &journal).unwrap();
    assert_eq!(
        journal.events(),
        [Event::Clear, Event::Sleep(30), Event::Clear]
    );
    drop(transport);

    let journal = Journal::default();
    let _plain = open(&SerialConfig::new("fake"), &journal).unwrap();
    assert!(journal.events().is_empty());
}

/// Control: discard the result of either `clear_buffers` call.
#[test]
fn a_port_that_fails_during_open_is_a_typed_error_and_is_closed() {
    let config = SerialConfig::new("fake")
        .clear_on_open(true)
        .settle_on_open(Duration::from_millis(30));
    for fail_at in [0, 1] {
        let journal = Journal {
            fail_at: Some(fail_at),
            ..Journal::default()
        };
        assert!(matches!(
            open(&config, &journal),
            Err(SerialTransportError::Configure(_))
        ));
        assert_eq!(journal.events().last(), Some(&Event::Closed), "{fail_at}");
    }
    let refused = BoardSerialTransport::<FakePort, 96>::open_with(
        &config,
        |_| Err(unplugged()),
        |_| panic!("nothing to settle"),
    );
    assert!(matches!(refused, Err(SerialTransportError::Open(_))));
    // The real opener, given a path that cannot exist.
    assert!(matches!(
        BoardSerialTransport::<_, 96>::open(&SerialConfig::new("/nonexistent/board-vm-port")),
        Err(SerialTransportError::Open(_))
    ));
}

/// Control: drop the `drop(port)` before the settle wait; ignore either
/// `set_dtr` result.
#[test]
fn the_bootloader_touch_closes_before_settling_and_stops_at_a_failure() {
    let touch = |journal: &Journal, settle: u64| {
        touch_bootloader_with(
            || Ok(FakePort(journal.clone())),
            Duration::from_millis(settle),
            journal.sleeper(),
        )
    };
    let journal = Journal::default();
    touch(&journal, 9).unwrap();
    assert_eq!(
        journal.events(),
        [
            Event::Dtr(true),
            Event::Sleep(50),
            Event::Dtr(false),
            Event::Closed,
            Event::Sleep(9),
        ]
    );
    for (fail_at, operations) in [(0, 1), (1, 3)] {
        let journal = Journal {
            fail_at: Some(fail_at),
            ..Journal::default()
        };
        assert!(touch(&journal, 9).is_err());
        // The events up to the failure, then the close; no settle wait.
        assert_eq!(journal.events().len(), operations + 1, "{fail_at}");
        assert_eq!(journal.events().last(), Some(&Event::Closed));
    }
    assert!(touch_bootloader_with::<FakePort>(
        || Err(unplugged()),
        Duration::ZERO,
        |_| panic!("never opened")
    )
    .is_err());
}

/// Random noise, silence and errors between good replies: every exchange ends,
/// no accepted frame is invented, and the link always comes back.
#[test]
fn random_port_behaviour_never_panics_and_always_recovers() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let mut transport =
            Transport::from_stream(FaultyStream::new().max_read(1 + rng.below(8)));
        for id in 1..=4u16 {
            for _ in 0..rng.below(4) {
                let step = match rng.below(4) {
                    0 => Step::Error(ErrorKind::TimedOut),
                    1 => Step::Eof,
                    2 => Step::Data({
                        let len = rng.below(200);
                        rng.bytes(len)
                    }),
                    _ => Step::Data(reply(id)),
                };
                port_line(&mut transport).push(step);
            }
            if let Ok(bytes) = exchange(&mut transport, id) {
                if let Ok(frame) = decode_frame(&bytes) {
                    assert!(frame.request_id >= id, "seed {seed:#x}: stale frame");
                }
            }
        }
        // Drain whatever the noise left, then the link must answer correctly.
        let mut out = [0; 80];
        while port_line(&mut transport).pending_steps() > 0 {
            let _ = transport.receive_raw_frame(&mut out);
        }
        let mut answered = false;
        for id in 100..103u16 {
            port_line(&mut transport).push(Step::Data(reply(id)));
            answered = exchange(&mut transport, id) == Ok(raw(FLAG_IS_RESPONSE, id));
            if answered {
                break;
            }
        }
        assert!(answered, "seed {seed:#x}");
    }
}
