//! # Bad frames and small buffers against the loopback board
//!
//! The loopback board is the fake device behind most host tests, so it has to
//! reject what a real one rejects: damaged frames, noise and undersized
//! buffers must be typed errors, and the board must keep answering.
//!
//! "Control" names the change that makes a test fail.

use board_vm_link_faults::{mutate, SeededRng};
use board_vm_loopback::{LoopbackBoard, LoopbackError};
use board_vm_protocol::{
    decode_frame, encode_frame, Frame, MessageType, FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};

const SEED: u64 = 0xB0A2_100B_0000_0001;

type Board = LoopbackBoard<64, 8, 4>;

fn request(message_type: MessageType, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; payload.len() + 16];
    let len = encode_frame(
        &Frame {
            flags: FLAG_RESPONSE_REQUIRED,
            message_type,
            request_id: 5,
            payload,
        },
        &mut out,
    )
    .unwrap();
    out.truncate(len);
    out
}

fn handle(board: &mut Board, frame: &[u8]) -> Result<Vec<u8>, LoopbackError> {
    let (mut payload, mut out) = ([0; 256], [0; 320]);
    let len = board.handle_raw_frame(frame, &mut payload, &mut out)?;
    Ok(out[..len].to_vec())
}

fn assert_still_answers(board: &mut Board, context: &str) {
    let reply = handle(board, &request(MessageType::PING, &[])).expect(context);
    let frame = decode_frame(&reply).unwrap();
    assert_eq!(
        (frame.message_type, frame.request_id),
        (MessageType::PONG, 5),
        "{context}"
    );
    assert_ne!(frame.flags & FLAG_IS_RESPONSE, 0);
}

/// One damaged byte or a truncation is never accepted.
///
/// Control: skip the CRC comparison in `board_vm_protocol::decode_frame`.
#[test]
fn damaged_frames_are_refused_and_the_board_keeps_answering() {
    let mut board = Board::new();
    let good = request(MessageType::PING, &[]);
    for case in 0..5_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let at = rng.below(1 << 16);
        let damaged = match rng.below(4) {
            0 => mutate::drop_byte(&good, at),
            1 => mutate::duplicate_byte(&good, at),
            2 => mutate::flip_bit(&good, at),
            _ => mutate::truncate(&good, at),
        };
        assert!(
            matches!(
                handle(&mut board, &damaged),
                Err(LoopbackError::Protocol(_))
            ),
            "seed {seed:#x}: {damaged:02x?}"
        );
        assert_still_answers(&mut board, "after damage");
    }
}

/// Well-formed envelopes with random contents, and pure noise: always `Ok` or
/// `Err`, never a panic.
#[test]
fn random_frames_never_panic() {
    let mut board = Board::new();
    for case in 0..8_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let len = rng.below(120);
        let frame = if rng.below(2) == 0 {
            rng.bytes(len)
        } else {
            let payload = rng.bytes(len);
            request(MessageType(rng.below(0x18) as u8), &payload)
        };
        let _ = handle(&mut board, &frame);
        if case % 100 == 0 {
            // A stored program may be mid-upload; a ping is answered anyway.
            assert_still_answers(&mut board, &format!("seed {seed:#x}"));
        }
    }
}

/// Every undersized buffer is an error: either the call fails, or the shorter
/// `ERROR` frame fits and is returned. Never a shortened report.
///
/// Control: report a response that does not fit as success.
#[test]
fn undersized_buffers_are_typed_errors() {
    let caps = request(MessageType::CAPS_QUERY, &[]);
    let mut board = Board::new();
    let whole = handle(&mut board, &caps).unwrap().len();
    for size in 0..whole {
        let (mut payload, mut out) = ([0; 256], vec![0; size]);
        if let Ok(len) = board.handle_raw_frame(&caps, &mut payload, &mut out) {
            let frame = decode_frame(&out[..len]).expect("a whole frame");
            assert_eq!(frame.message_type, MessageType::ERROR, "size {size}");
        }
        assert_still_answers(&mut board, "after a short buffer");
    }
    for size in 0..8 {
        let (mut payload, mut out) = (vec![0; size], [0; 320]);
        if let Ok(len) = board.handle_raw_frame(&caps, &mut payload, &mut out) {
            let frame = decode_frame(&out[..len]).expect("a whole frame");
            assert_eq!(frame.message_type, MessageType::ERROR, "payload {size}");
        }
    }
}
