//! # A UART that drops bytes, flags errors and stops taking data
//!
//! `FakeUart` is a `BlockingUart` over a scripted `FaultyStream`. The device
//! endpoint and a real `BoardVmDevice` sit on top of `UartByteStream`, so
//! each test sees what firmware would see.
//!
//! The recovery step for a UART is nothing: keep serving. A damaged frame costs
//! at most itself (and, when its delimiter was lost, the frame after it).
//!
//! "Control" names the change that makes a test fail.

use std::io::{ErrorKind, Read, Write};

use board_vm_device::{
    BoardVmDevice, DeviceByteStream, DeviceDescriptor, DeviceStreamEndpoint, DeviceStreamError,
    DeviceStreamPoll,
};
use board_vm_link_faults::{
    mutate, FaultyStream, SeededRng, Step, WriteStep, PING_WIRE, PONG_WIRE,
};
use board_vm_loopback::FakeHal;
use board_vm_uart::{BlockingUart, UartByteStream};

const SEED: u64 = 0xB0A2_0A27_0000_0001;

struct FakeUart {
    line: FaultyStream,
}

impl BlockingUart for FakeUart {
    type Error = ErrorKind;

    fn read_byte(&mut self) -> Result<u8, ErrorKind> {
        let mut byte = [0];
        match self.line.read(&mut byte) {
            Ok(1) => Ok(byte[0]),
            Ok(_) => Err(ErrorKind::UnexpectedEof),
            Err(error) => Err(error.kind()),
        }
    }

    fn write_byte(&mut self, byte: u8) -> Result<(), ErrorKind> {
        match self.line.write(&[byte]) {
            Ok(1) => Ok(()),
            Ok(_) => Err(ErrorKind::WriteZero),
            Err(error) => Err(error.kind()),
        }
    }

    fn flush(&mut self) -> Result<(), ErrorKind> {
        self.line.flush().map_err(|error| error.kind())
    }
}

type Endpoint = DeviceStreamEndpoint<UartByteStream<FakeUart>, 64, 48, 32>;
type Device = BoardVmDevice<'static, FakeHal, 64, 8, 4>;

fn setup() -> (Endpoint, Device) {
    let uart = FakeUart {
        line: FaultyStream::new(),
    };
    (
        DeviceStreamEndpoint::new(UartByteStream::new(uart)),
        BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("uart-faults", 1),
            FakeHal::new(),
        ),
    )
}

fn line(endpoint: &mut Endpoint) -> &mut FaultyStream {
    &mut endpoint.inner_mut().uart_mut().line
}

fn serve_ping(endpoint: &mut Endpoint, device: &mut Device) -> bool {
    line(endpoint).push(Step::Data(PING_WIRE.to_vec()));
    let before = line(endpoint).written().len();
    let served = endpoint.serve_one(device) == Ok(PONG_WIRE.len());
    served && line(endpoint).written()[before..] == PONG_WIRE
}

/// Overrun, framing, parity (modelled as distinct error kinds) at every point
/// in a frame, with and without the byte being lost.
///
/// Control: in `UartByteStream::read_byte`, turn an error into `Ok(0)`.
#[test]
fn a_line_error_is_reported_and_the_link_recovers() {
    for kind in [
        ErrorKind::Other,        // overrun
        ErrorKind::InvalidData,  // framing
        ErrorKind::InvalidInput, // parity
    ] {
        for cut in 0..PING_WIRE.len() {
            for byte_lost in [false, true] {
                let (mut endpoint, mut device) = setup();
                let context = format!("{kind:?} at {cut}, lost: {byte_lost}");
                // An empty `Data` step would be a zero-length read.
                if cut > 0 {
                    line(&mut endpoint).push(Step::Data(PING_WIRE[..cut].to_vec()));
                }
                line(&mut endpoint).push(Step::Error(kind));
                assert_eq!(
                    endpoint.serve_one(&mut device),
                    Err(DeviceStreamError::Stream(kind)),
                    "{context}"
                );
                let resume = cut + usize::from(byte_lost);
                if resume < PING_WIRE.len() {
                    line(&mut endpoint).push(Step::Data(PING_WIRE[resume..].to_vec()));
                }
                // The interrupted frame: served whole, or refused.
                while line(&mut endpoint).pending_bytes() > 0 {
                    let _ = endpoint.serve_one(&mut device);
                }
                // A lost delimiter glues it to the next one, never further.
                let first = serve_ping(&mut endpoint, &mut device);
                assert!(first || serve_ping(&mut endpoint, &mut device), "{context}");
            }
        }
    }
}

/// Control: make `BlockingUart::write_all` ignore `write_byte`'s error.
#[test]
fn a_failed_write_is_reported_and_the_next_request_is_served() {
    for sent in 0..PONG_WIRE.len() {
        let (mut endpoint, mut device) = setup();
        for _ in 0..sent {
            line(&mut endpoint).push_write(WriteStep::Accept(1));
        }
        line(&mut endpoint).push_write(WriteStep::Error(ErrorKind::BrokenPipe));
        line(&mut endpoint).push(Step::Data(PING_WIRE.to_vec()));
        assert_eq!(
            endpoint.serve_one(&mut device),
            Err(DeviceStreamError::Stream(ErrorKind::BrokenPipe))
        );
        assert_eq!(line(&mut endpoint).written().len(), sent);
        assert!(serve_ping(&mut endpoint, &mut device), "after {sent} bytes");
    }
}

/// `serve_available` returns within a bound even if the line never stops.
/// (`serve_one` is the blocking form: a stuck line blocks it, as silence does.)
///
/// Control: remove the read budget in `read_available_wire_frame`.
#[test]
fn a_stuck_line_is_bounded_per_poll_and_recovers() {
    for level in [0xFF, 0x00] {
        let (mut endpoint, mut device) = setup();
        line(&mut endpoint).push(Step::Stuck(level));
        for _ in 0..50 {
            let before = line(&mut endpoint).read_calls();
            let result = endpoint.serve_available(&mut device);
            assert!(
                line(&mut endpoint).read_calls() - before <= 65,
                "{result:?}"
            );
            assert!(!matches!(result, Ok(DeviceStreamPoll::Served(_))) || level == 0);
        }
        *line(&mut endpoint) = FaultyStream::with_read(&[0]);
        // Whatever the stuck line left ends at this delimiter.
        for _ in 0..3 {
            let _ = endpoint.serve_available(&mut device);
        }
        assert!(serve_ping(&mut endpoint, &mut device), "level {level:#x}");
    }
}

/// Dropped, duplicated, swapped, flipped and truncated bytes, and pure noise.
/// Nothing panics, a damaged ping is never answered with a pong, and the link
/// is back within two pings.
///
/// Control: skip the CRC comparison in `board_vm_protocol::decode_frame`.
#[test]
fn damaged_and_random_input_never_wedges_the_device() {
    for case in 0..5_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let at = rng.below(1 << 16);
        let damaged = match rng.below(6) {
            0 => mutate::drop_byte(&PING_WIRE, at),
            1 => mutate::duplicate_byte(&PING_WIRE, at),
            2 => mutate::swap_adjacent(&PING_WIRE, at),
            3 => mutate::flip_bit(&PING_WIRE, at),
            4 => mutate::truncate(&PING_WIRE, at),
            _ => {
                let len = rng.below(200);
                rng.bytes(len)
            }
        };
        let (mut endpoint, mut device) = setup();
        line(&mut endpoint).push(Step::Data(damaged.clone()));
        while line(&mut endpoint).pending_bytes() > 0 {
            let _ = endpoint.serve_one(&mut device);
        }
        let written = line(&mut endpoint).written();
        assert!(
            damaged.starts_with(&PING_WIRE) || !written.windows(10).any(|w| w == PONG_WIRE),
            "seed {seed:#x}: {damaged:02x?}"
        );
        let first = serve_ping(&mut endpoint, &mut device);
        assert!(
            first || serve_ping(&mut endpoint, &mut device),
            "seed {seed:#x}"
        );
    }
}

/// Control: stop `UartByteStream` forwarding `flush` or `write_all`.
#[test]
fn the_adapter_forwards_bytes_in_both_directions() {
    let mut stream = UartByteStream::new(FakeUart {
        line: FaultyStream::with_read(&[7]),
    });
    assert_eq!(stream.try_read_byte(), Ok(Some(7)));
    assert_eq!(stream.read_byte(), Err(ErrorKind::TimedOut));
    stream.write_all(&[1, 2, 3]).unwrap();
    stream.flush().unwrap();
    assert_eq!(stream.uart().line.written(), [1, 2, 3]);
    stream
        .uart_mut()
        .line
        .fail_next_flush(ErrorKind::BrokenPipe);
    assert_eq!(stream.flush(), Err(ErrorKind::BrokenPipe));
}
