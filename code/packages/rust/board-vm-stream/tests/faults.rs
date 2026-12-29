//! # The stream framing against a link that misbehaves
//!
//! `StreamTransport` is what turns a byte stream into Board VM frames, so TCP,
//! serial and Bluetooth RFCOMM all inherit whatever it does when the stream
//! misbehaves. Three questions are asked of every fault:
//!
//! 1. Is it reported as a typed error (no panic, no hang, no silent
//!    truncation)?
//! 2. Does the next exchange work, after the documented recovery step?
//! 3. Is the work bounded, even if the line never recovers?
//!
//! ## Recovery, as documented on `StreamTransport`
//!
//! Nothing needs to be called. After a failure the transport remembers that the
//! link may be out of step and, on the next exchange, discards what is left of
//! the old conversation.
//!
//! ## Negative controls
//!
//! Each test names, under "Control", a change to `src/lib.rs` that makes it
//! fail. They were run once by hand; repeat them the same way.

use std::io::ErrorKind;

use board_vm_link_faults::{mutate, FaultyStream, SeededRng, Step, WriteStep};
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame, encode_wire_frame, Frame, MessageType,
    FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};
use board_vm_stream::{StreamTransport, StreamTransportError};

const SEED: u64 = 0xB0A2_D57E_0000_0001;

type Transport = StreamTransport<FaultyStream, 96>;

fn raw(flags: u8, request_id: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; payload.len() + 16];
    let len = encode_frame(
        &Frame {
            flags,
            message_type: MessageType::PING,
            request_id,
            payload,
        },
        &mut out,
    )
    .unwrap();
    out.truncate(len);
    out
}

fn request(id: u16) -> Vec<u8> {
    raw(FLAG_RESPONSE_REQUIRED, id, &[])
}

fn response(id: u16) -> Vec<u8> {
    raw(FLAG_IS_RESPONSE, id, &id.to_le_bytes())
}

fn wire(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0; raw.len() + raw.len() / 254 + 2];
    let len = encode_wire_frame(raw, &mut out).unwrap();
    out.truncate(len);
    out
}

fn transport() -> Transport {
    StreamTransport::new(FaultyStream::new())
}

fn feed(transport: &mut Transport, step: Step) {
    transport.inner_mut().push(step);
}

fn exchange(transport: &mut Transport, id: u16) -> Result<Vec<u8>, StreamTransportError> {
    let mut out = [0; 80];
    let len = transport.exchange_raw_frame_checked(&request(id), &mut out)?;
    Ok(out[..len].to_vec())
}

/// Control: replace `read_byte`'s `Interrupted` arm with an immediate
/// `return Err(Io)`.
#[test]
fn a_slow_trickle_with_interrupts_is_still_one_frame() {
    let mut transport = StreamTransport::<_, 96>::new(FaultyStream::new().max_read(1));
    let bytes = wire(&response(1));
    for byte in &bytes {
        feed(&mut transport, Step::Error(ErrorKind::Interrupted));
        feed(&mut transport, Step::Data(vec![*byte]));
    }
    assert_eq!(exchange(&mut transport, 1), Ok(response(1)));
}

/// Control: remove the `MAX_CONSECUTIVE_INTERRUPTS` check (the test then never
/// returns; run it under a timeout).
#[test]
fn an_endless_interrupt_storm_ends_in_an_error() {
    let mut transport = transport();
    for _ in 0..5_000 {
        feed(&mut transport, Step::Error(ErrorKind::Interrupted));
    }
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert_eq!(exchange(&mut transport, 1), Err(StreamTransportError::Io));
    assert!(transport.inner().read_calls() <= 1_100);
}

/// Every way a read can fail part way through a frame is `Io`; the tail of that
/// frame and the next response then arrive together.
///
/// Control: drop `if recovering` skipping (make `stale` always false).
#[test]
fn a_failure_mid_frame_is_typed_and_the_next_exchange_recovers() {
    let faults = [
        Step::Error(ErrorKind::TimedOut),
        Step::Error(ErrorKind::WouldBlock),
        Step::Error(ErrorKind::ConnectionReset),
        Step::Error(ErrorKind::BrokenPipe),
        Step::Eof,
        Step::Data(Vec::new()), // a zero-length read
    ];
    let first = wire(&response(1));
    for fault in faults {
        for cut in 1..first.len() {
            let mut transport = transport();
            feed(&mut transport, Step::Data(first[..cut].to_vec()));
            feed(&mut transport, fault.clone());
            assert_eq!(
                exchange(&mut transport, 1),
                Err(StreamTransportError::Io),
                "{fault:?} cut at {cut}"
            );
            feed(&mut transport, Step::Data(first[cut..].to_vec()));
            feed(&mut transport, Step::Data(wire(&response(2))));
            assert_eq!(
                exchange(&mut transport, 2),
                Ok(response(2)),
                "{fault:?} cut at {cut}"
            );
        }
    }
}

/// The classic serial failure: the reply is merely late. Without skipping, every
/// later exchange would read the previous reply, for ever.
///
/// Control: remove the `self.was_sent(..)` clause and the `recovering` clauses.
#[test]
fn a_late_reply_does_not_leave_the_link_one_frame_behind() {
    let mut transport = transport();
    assert_eq!(exchange(&mut transport, 1), Err(StreamTransportError::Io));
    feed(&mut transport, Step::Data(wire(&response(1))));
    feed(&mut transport, Step::Data(wire(&response(2))));
    assert_eq!(exchange(&mut transport, 2), Ok(response(2)));
    feed(&mut transport, Step::Data(wire(&response(3))));
    assert_eq!(exchange(&mut transport, 3), Ok(response(3)));
    assert_eq!(transport.inner().pending_bytes(), 0);
}

/// No failure is ever seen here, so only the memory of sent ids can help.
///
/// Control: remove the `self.was_sent(..)` clause.
#[test]
fn a_duplicated_reply_is_discarded_by_the_next_exchange() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(wire(&response(1))));
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert_eq!(exchange(&mut transport, 1), Ok(response(1)));
    feed(&mut transport, Step::Data(wire(&response(2))));
    assert_eq!(exchange(&mut transport, 2), Ok(response(2)));
}

/// A skip is recorded, so a caller whose answer never comes can say why.
///
/// Control: do not reset `skipped` at the start of an exchange.
#[test]
fn what_was_skipped_is_reported_for_that_exchange_only() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert_eq!(exchange(&mut transport, 1), Ok(response(1)));
    assert_eq!(transport.skipped_stale(), None);
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert_eq!(exchange(&mut transport, 2), Err(StreamTransportError::Io));
    assert_eq!(transport.skipped_stale(), Some((1, 1)));
    feed(&mut transport, Step::Data(wire(&response(3))));
    assert_eq!(exchange(&mut transport, 3), Ok(response(3)));
    assert_eq!(transport.skipped_stale(), None);
}

/// Skipping must not hide a peer that is simply wrong: an id this host never
/// sent is handed to the caller, which reports `RequestIdMismatch`.
///
/// Control: make `stale` true for every response whose id differs.
#[test]
fn a_reply_with_an_id_never_sent_is_not_swallowed() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(wire(&response(999))));
    assert_eq!(exchange(&mut transport, 1), Ok(response(999)));
}

/// Stale frames are skipped, but not without limit.
///
/// Control: remove `skipped < MAX_STALE_FRAMES`.
#[test]
fn endless_stale_replies_are_bounded() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert!(exchange(&mut transport, 1).is_ok());
    for _ in 0..100 {
        feed(&mut transport, Step::Data(wire(&response(1))));
    }
    assert_eq!(exchange(&mut transport, 2), Ok(response(1)));
    assert!(transport.inner().pending_bytes() >= 80 * wire(&response(1)).len());
}

/// A lone zero is a delimiter with nothing in front of it: a serial break, or a
/// flush from the peer. It is not a frame.
///
/// Control: remove the `len == 0` empty-frame arm.
#[test]
fn stray_delimiters_are_ignored_but_bounded() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(vec![0, 0, 0]));
    feed(&mut transport, Step::Data(wire(&response(1))));
    assert_eq!(exchange(&mut transport, 1), Ok(response(1)));

    let mut stuck = self::transport();
    feed(&mut stuck, Step::Stuck(0));
    assert!(matches!(
        exchange(&mut stuck, 1),
        Err(StreamTransportError::Protocol(_))
    ));
    assert!(stuck.inner().read_calls() <= 32);
}

/// Control: remove `self.discarding_oversize = true`.
#[test]
fn an_oversized_frame_is_dropped_whole() {
    let mut transport = transport();
    let mut long = vec![1u8; 150];
    long.push(0);
    feed(&mut transport, Step::Data(long));
    assert_eq!(
        exchange(&mut transport, 1),
        Err(StreamTransportError::FrameTooLarge)
    );
    feed(&mut transport, Step::Data(wire(&response(2))));
    // Read the reply directly: no skipping is involved, so this passes only if
    // the oversized frame's tail was thrown away first.
    let mut out = [0; 80];
    let len = transport.receive_raw_frame(&mut out).unwrap();
    assert_eq!(&out[..len], response(2));
}

/// A line that never produces a delimiter: every call returns, and the link
/// works again once the line does.
///
/// Control: make `discard_oversize` loop until it sees a zero (the test then
/// never returns).
#[test]
fn a_stuck_line_is_bounded_on_every_call() {
    let mut transport = transport();
    feed(&mut transport, Step::Stuck(0x55));
    for attempt in 0..5 {
        let before = transport.inner().read_calls();
        let mut out = [0; 80];
        assert_eq!(
            transport.receive_raw_frame(&mut out),
            Err(StreamTransportError::FrameTooLarge),
            "attempt {attempt}"
        );
        assert!(transport.inner().read_calls() - before <= 4 * 96);
    }
    // The line recovers: swap in a healthy script behind the same transport.
    *transport.inner_mut() = FaultyStream::with_read(&[0x55, 0]);
    feed(&mut transport, Step::Data(wire(&response(9))));
    assert_eq!(exchange(&mut transport, 9), Ok(response(9)));
}

/// A frame cut off by a write failure must not be glued to the next one.
///
/// Control: remove the `self.torn_write` delimiter in `send_raw_frame`.
#[test]
fn a_failed_write_is_typed_and_the_next_request_starts_clean() {
    let faults = [
        WriteStep::Error(ErrorKind::BrokenPipe),
        WriteStep::Error(ErrorKind::TimedOut),
        WriteStep::Error(ErrorKind::WouldBlock),
        WriteStep::Accept(0),
    ];
    for fault in faults {
        let mut transport = transport();
        transport.inner_mut().push_write(WriteStep::Accept(3));
        transport.inner_mut().push_write(fault);
        assert_eq!(
            exchange(&mut transport, 1),
            Err(StreamTransportError::Io),
            "{fault:?}"
        );
        // The device answers the junk with an error reply (id 0) first.
        feed(&mut transport, Step::Data(wire(&response(0))));
        feed(&mut transport, Step::Data(wire(&response(2))));
        assert_eq!(exchange(&mut transport, 2), Ok(response(2)), "{fault:?}");

        let sent = transport.inner().written();
        let last = sent[..sent.len() - 1]
            .iter()
            .rposition(|byte| *byte == 0)
            .expect("a delimiter separates the torn frame from the new one");
        let mut decoded = [0; 80];
        let len = decode_wire_frame(&sent[last + 1..], &mut decoded).unwrap();
        assert_eq!(&decoded[..len], request(2), "{fault:?}");
    }
}

/// Short and interrupted writes are not faults at all, and a failed flush is.
///
/// Control: replace `write_all` with a single `write`; ignore `flush`'s result.
#[test]
fn short_writes_complete_and_a_failed_flush_is_reported() {
    let mut transport = transport();
    for _ in 0..4 {
        transport.inner_mut().push_write(WriteStep::Accept(1));
        transport
            .inner_mut()
            .push_write(WriteStep::Error(ErrorKind::Interrupted));
    }
    let sent = transport.send_raw_frame(&request(1)).unwrap();
    assert_eq!(transport.inner().written().len(), sent);

    transport.inner_mut().fail_next_flush(ErrorKind::BrokenPipe);
    assert_eq!(
        transport.send_raw_frame(&request(2)),
        Err(StreamTransportError::Io)
    );
}

/// Bad input from above is refused before anything reaches the wire.
///
/// Control: remove the `?` on `encode_wire_frame` (write a truncated frame).
#[test]
fn oversized_callers_are_refused_without_writing() {
    let mut transport = StreamTransport::<_, 16>::new(FaultyStream::new());
    assert_eq!(
        transport.send_raw_frame(&[1; 64]),
        Err(StreamTransportError::FrameTooLarge)
    );
    assert!(transport.inner().written().is_empty());

    let mut none = StreamTransport::<_, 0>::new(FaultyStream::new());
    assert!(none.send_raw_frame(&[1]).is_err());
    let mut out = [0; 8];
    assert_eq!(
        none.receive_raw_frame(&mut out),
        Err(StreamTransportError::FrameTooLarge)
    );
}

/// Control: replace the decode error with `Ok(raw_out.len())`.
#[test]
fn a_small_output_buffer_is_an_error_not_a_truncation() {
    let mut transport = transport();
    feed(&mut transport, Step::Data(wire(&response(1))));
    let mut out = [0; 4];
    assert_eq!(
        transport.receive_raw_frame(&mut out),
        Err(StreamTransportError::FrameTooLarge)
    );
}

/// One dropped, duplicated, swapped, flipped or truncated wire byte never turns
/// into a different accepted frame, and the link recovers.
///
/// Control: skip the CRC comparison in `board_vm_protocol::decode_frame`.
#[test]
fn damaged_replies_are_never_accepted_as_something_else() {
    let mut rng = SeededRng::new(SEED);
    for case in 0..4_000 {
        let good = response(1);
        let clean = wire(&good);
        let at = rng.below(1 << 16);
        let damaged = match case % 5 {
            0 => mutate::drop_byte(&clean, at),
            1 => mutate::duplicate_byte(&clean, at),
            2 => mutate::swap_adjacent(&clean, at),
            3 => mutate::flip_bit(&clean, at),
            _ => mutate::truncate(&clean, at),
        };
        let context = format!("seed {SEED:#x} case {case}: {damaged:02x?}");
        let mut transport = transport();
        feed(&mut transport, Step::Data(damaged));
        if let Ok(bytes) = exchange(&mut transport, 1) {
            if decode_frame(&bytes).is_ok() {
                assert_eq!(bytes, good, "{context}");
            }
        }
        // Whatever was left, a delimiter from the peer and a good reply follow.
        feed(&mut transport, Step::Data(vec![0]));
        feed(&mut transport, Step::Data(wire(&response(2))));
        // A truncated reply may take one more exchange to clear; never more.
        let next = exchange(&mut transport, 2);
        if next.as_deref() != Ok(&response(2)[..]) {
            feed(&mut transport, Step::Data(wire(&response(3))));
            assert_eq!(exchange(&mut transport, 3), Ok(response(3)), "{context}");
        }
    }
}

/// Valid frames buried in delimiter-terminated noise are each recovered exactly
/// once, in order.
///
/// Control: make `read_wire_frame` keep `len` across a delimiter.
#[test]
fn every_frame_in_noise_is_recovered_exactly_once() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let mut bytes = Vec::new();
        let mut sent = Vec::new();
        for id in 1..=(1 + rng.below(6) as u16) {
            for _ in 0..rng.below(3) {
                let len = rng.below(200); // may be longer than the buffer
                bytes.extend(rng.nonzero_bytes(len));
                bytes.push(0);
            }
            let payload_len = rng.below(48);
            let frame = raw(FLAG_IS_RESPONSE, id, &rng.bytes(payload_len));
            bytes.extend(wire(&frame));
            sent.push(frame);
        }
        let mut transport = StreamTransport::<_, 96>::new(
            FaultyStream::with_read(&bytes).max_read(1 + rng.below(9)),
        );
        let mut received = Vec::new();
        let mut out = [0; 80];
        loop {
            match transport.receive_raw_frame(&mut out) {
                Ok(len) if decode_frame(&out[..len]).is_ok() => received.push(out[..len].to_vec()),
                Err(StreamTransportError::Io) => break,
                _ => {}
            }
        }
        assert_eq!(received, sent, "seed {seed:#x}");
    }
}

/// Arbitrary bytes never panic, never loop without reading, and never produce
/// more than the caller's buffer holds.
#[test]
fn random_streams_never_panic_or_overrun() {
    for case in 0..4_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let len = rng.below(600);
        let bytes: Vec<u8> = (0..len)
            .map(|_| if rng.below(12) == 0 { 0 } else { rng.byte() })
            .collect();
        let mut transport = StreamTransport::<_, 32>::new(FaultyStream::with_read(&bytes));
        let mut out = [0xA5u8; 40];
        for round in 0..len + 2 {
            let result = transport.receive_raw_frame(&mut out[..24]);
            if let Ok(n) = result {
                assert!(n <= 24, "seed {seed:#x}");
            }
            assert_eq!(&out[24..], &[0xA5; 16], "seed {seed:#x}");
            if result == Err(StreamTransportError::Io) {
                break;
            }
            assert!(round <= len, "seed {seed:#x}: no progress");
        }
    }
}
