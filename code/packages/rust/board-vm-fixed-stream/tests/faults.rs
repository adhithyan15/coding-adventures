//! # The fixed-buffer stream: exhausted input, full output, hostile input
//!
//! This crate *is* a fake wire (firmware probes and tests use it), so its
//! faults are its limits. The properties are checked against a plain `Vec`
//! model, and a device runs on top of it with damaged input.
//!
//! "Control" names the change that makes a test fail.

use board_vm_device::{
    BoardVmDevice, DeviceByteStream, DeviceDescriptor, DeviceStreamEndpoint, DeviceStreamError,
};
use board_vm_fixed_stream::{FixedByteStream, FixedStreamError};
use board_vm_link_faults::{mutate, SeededRng, PING_WIRE, PONG_WIRE};
use board_vm_loopback::FakeHal;

const SEED: u64 = 0xB0A2_F12E_0000_0001;

/// Random reads and writes behave like a bounded queue: a write is all or
/// nothing, and the end of input stays the end.
///
/// Control: copy `min(len, room)` bytes before reporting `BufferTooSmall`; or
/// advance `read_offset` past `read_len`.
#[test]
fn the_stream_matches_a_bounded_model() {
    for case in 0..5_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let input_len = rng.below(17);
        let input = rng.bytes(input_len);
        let mut stream = FixedByteStream::<16, 24>::with_read(&input).unwrap();
        let (mut read, mut written) = (0, Vec::new());
        for _ in 0..40 {
            if rng.below(2) == 0 {
                let expected = input.get(read).copied().ok_or(FixedStreamError::EndOfInput);
                read += usize::from(expected.is_ok());
                assert_eq!(stream.read_byte(), expected, "seed {seed:#x}");
            } else {
                let len = rng.below(12);
                let bytes = rng.bytes(len);
                let fits = written.len() + len <= 24;
                assert_eq!(stream.write_all(&bytes).is_ok(), fits, "seed {seed:#x}");
                if fits {
                    written.extend(bytes);
                }
            }
            assert_eq!(stream.written(), written, "seed {seed:#x}");
            assert_eq!(stream.remaining_input(), input.len() - read);
        }
    }
}

/// Control: accept a script longer than the buffer.
#[test]
fn bad_sizes_from_the_caller_are_typed_errors() {
    assert_eq!(
        FixedByteStream::<0, 0>::with_read(&[1]).unwrap_err(),
        FixedStreamError::BufferTooSmall
    );
    let mut none = FixedByteStream::<0, 0>::with_read(&[]).unwrap();
    assert_eq!(none.read_byte(), Err(FixedStreamError::EndOfInput));
    assert_eq!(none.write_all(&[1]), Err(FixedStreamError::BufferTooSmall));
    assert_eq!(none.write_all(&[]), Ok(()));
}

fn device() -> BoardVmDevice<'static, FakeHal, 64, 8, 4> {
    BoardVmDevice::new(
        DeviceDescriptor::blink_mvp("fixed-faults", 1),
        FakeHal::new(),
    )
}

/// A frame cut short ends in `EndOfInput`; a response that does not fit is an
/// error with nothing half-written.
///
/// Control: return `Ok(0)` for `EndOfInput`; or write partially when full.
#[test]
fn truncation_and_a_full_output_surface_through_the_device() {
    for cut in 0..PING_WIRE.len() {
        let stream = FixedByteStream::<16, 16>::with_read(&PING_WIRE[..cut]).unwrap();
        let mut endpoint = DeviceStreamEndpoint::<_, 64, 48, 32>::new(stream);
        assert_eq!(
            endpoint.serve_one(&mut device()),
            Err(DeviceStreamError::Stream(FixedStreamError::EndOfInput))
        );
        assert!(endpoint.inner().written().is_empty());
    }
    let stream = FixedByteStream::<16, 9>::with_read(&PING_WIRE).unwrap();
    let mut endpoint = DeviceStreamEndpoint::<_, 64, 48, 32>::new(stream);
    assert_eq!(
        endpoint.serve_one(&mut device()),
        Err(DeviceStreamError::Stream(FixedStreamError::BufferTooSmall))
    );
    assert!(endpoint.inner().written().is_empty());
}

/// Damaged and random input: no panic, no pong for a damaged ping.
///
/// Control: skip the CRC comparison in `board_vm_protocol::decode_frame`.
#[test]
fn damaged_input_is_never_answered_as_a_ping() {
    for case in 0..5_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let at = rng.below(1 << 16);
        let damaged = match rng.below(5) {
            0 => mutate::drop_byte(&PING_WIRE, at),
            1 => mutate::duplicate_byte(&PING_WIRE, at),
            2 => mutate::swap_adjacent(&PING_WIRE, at),
            3 => mutate::flip_bit(&PING_WIRE, at),
            _ => {
                let len = rng.below(96);
                rng.bytes(len)
            }
        };
        let stream = FixedByteStream::<128, 256>::with_read(&damaged).unwrap();
        let mut endpoint = DeviceStreamEndpoint::<_, 64, 48, 32>::new(stream);
        let mut device = device();
        while endpoint.inner().remaining_input() > 0 {
            let _ = endpoint.serve_one(&mut device);
        }
        assert!(
            damaged.starts_with(&PING_WIRE)
                || !endpoint
                    .inner()
                    .written()
                    .windows(10)
                    .any(|w| w == PONG_WIRE),
            "seed {seed:#x}: {damaged:02x?}"
        );
    }
}
