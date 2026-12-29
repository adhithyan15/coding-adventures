//! External normal-build tests for board-vm-loopback.
//!
//! These tests are intended for `board-vm-loopback/tests/public_observer.rs`.
//! They deliberately use no private fields, `cfg(test)` state, or fault hooks.

use board_vm_loopback::{
    FakeEvent, FakeHal, LoopbackBoard, LoopbackError, FAKE_HAL_EVENT_CAPACITY,
};
use board_vm_protocol::{
    decode_error_payload, decode_frame, decode_run_report_header, encode_frame,
    encode_program_begin, encode_program_chunk, encode_program_end, encode_run_request, Frame,
    MessageType, ProgramBegin, ProgramChunk, ProgramEnd, ProgramFormat, ProtocolError, RunRequest,
    RunStatus, FLAG_IS_RESPONSE,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

const INVALID_BYTECODE: u16 = 0x0201;
const CONTRACT_CAPACITY: usize = 128;
const HALT: &[u8] = b"BVM1\x01\0\x01\0\x01\0\0";
const INVALID_STACK: &[u8] = b"BVM1\x01\0\0\0\x01\0\0";
const PARSE_ERROR: &[u8] = &[0xff];
const BLINK_MODULE: &[u8] = &[
    0x42, 0x56, 0x4d, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1a, 0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, 0x20,
    0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40,
    0x10, 0x30, 0xec, 0x00,
];

fn independent_crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn frame(message_type: MessageType, request_id: u16, flags: u8, payload: &[u8]) -> Vec<u8> {
    let mut output = vec![0; 768];
    let len = encode_frame(
        &Frame {
            flags,
            message_type,
            request_id,
            payload,
        },
        &mut output,
    )
    .unwrap();
    output.truncate(len);
    output
}

fn exchange<const P: usize, const S: usize, const H: usize>(
    board: &mut LoopbackBoard<P, S, H>,
    request: &[u8],
) -> Result<Vec<u8>, LoopbackError> {
    let mut payload = [0; 512];
    let mut response = [0; 768];
    let len = board.handle_raw_frame(request, &mut payload, &mut response)?;
    Ok(response[..len].to_vec())
}

fn assert_error(response: &[u8], request_id: u16, code: u16, message: &str) {
    let response = decode_frame(response).unwrap();
    assert_eq!(response.flags, 0x06);
    assert_eq!(response.message_type, MessageType::ERROR);
    assert_eq!(response.request_id, request_id);
    let error = decode_error_payload(response.payload).unwrap();
    assert_eq!(error.request_id, request_id);
    assert_eq!(error.code, code);
    assert_eq!(error.message, message);
    assert_eq!(error.program_id, 0xffff);
    assert_eq!(error.bytecode_offset, 0xffff_ffff);
}

#[test]
fn public_observer_retains_prefix_sticks_through_clear_and_resets() {
    assert_eq!(FAKE_HAL_EVENT_CAPACITY, 128);
    let mut hal = FakeHal::new();
    for value in 0u16..128 {
        hal.sleep_ms(value).unwrap();
    }
    hal.sleep_ms(0xaaaa).unwrap();
    assert_eq!(hal.events().len(), CONTRACT_CAPACITY);
    let expected: Vec<_> = (0u16..128).map(FakeEvent::SleepMs).collect();
    assert_eq!(hal.events(), expected.as_slice());
    assert!(hal.observer_overflowed());
    assert_eq!(hal.dropped_event_count(), 1);
    hal.clear_events();
    assert!(hal.events().is_empty());
    assert!(hal.observer_overflowed());
    assert_eq!(hal.dropped_event_count(), 1);
    hal.reset_event_observer();
    assert!(!hal.observer_overflowed());
    assert_eq!(hal.dropped_event_count(), 0);
}

#[test]
fn public_clone_is_independent_and_default_read_clock_modes_are_stable() {
    let mut original = FakeHal::default();
    assert_eq!(original, FakeHal::new());
    assert_eq!(original.now_ms(), 0);
    assert_eq!(
        original.gpio_open(9, GpioMode::InputPullup),
        Err(HalError::UnsupportedMode)
    );
    let token = original.gpio_open(9, GpioMode::Output).unwrap();
    assert_eq!(original.gpio_read(token), Ok(Level::Low));
    original.sleep_ms(13).unwrap();
    assert_eq!(<FakeHal as BoardHal>::now_ms(&original), 13);

    original.reset_event_observer();
    assert_eq!(FAKE_HAL_EVENT_CAPACITY, 128);
    for value in 0u16..128 {
        original.sleep_ms(value).unwrap();
    }
    original.sleep_ms(0xffff).unwrap();
    let mut clone = original.clone();
    assert_eq!(clone.events().len(), CONTRACT_CAPACITY);
    assert!(clone.observer_overflowed());
    assert_eq!(clone.dropped_event_count(), 1);
    original.clear_events();
    clone.sleep_ms(77).unwrap();
    assert!(original.events().is_empty());
    assert_eq!(clone.events().len(), CONTRACT_CAPACITY);
    assert_eq!(clone.dropped_event_count(), 2);
    assert_eq!(original.dropped_event_count(), 1);
    clone.reset_event_observer();
    assert!(clone.events().is_empty());
    assert_eq!(clone.dropped_event_count(), 0);
}

#[test]
fn public_frames_cover_reset_ping_envelope_truncation_and_vendor_errors() {
    let mut board = LoopbackBoard::<512, 8, 8>::default();
    let ping = frame(MessageType::PING, 7, 0, &[]);
    let response = exchange(&mut board, &ping).unwrap();
    let response_frame = decode_frame(&response).unwrap();
    assert_eq!(response_frame.request_id, 7);
    assert_eq!(response_frame.flags, 0x02);
    assert_eq!(response_frame.message_type, MessageType::PONG);
    assert!(response_frame.payload.is_empty());

    let reset = frame(MessageType::RESET_VM, 8, 0, &[]);
    let response = exchange(&mut board, &reset).unwrap();
    let response_frame = decode_frame(&response).unwrap();
    assert_eq!(response_frame.request_id, 8);
    assert_eq!(response_frame.flags, 0x02);
    assert_eq!(response_frame.message_type, MessageType::RESET_VM);
    assert!(response_frame.payload.is_empty());

    assert_eq!(
        board.handle_raw_frame(&[1, 2], &mut [0; 512], &mut [0; 768]),
        Err(LoopbackError::Protocol(ProtocolError::InputTooShort))
    );
    let id_zero = frame(MessageType::RESET_VM, 0, 0, &[]);
    assert_eq!(
        board.handle_raw_frame(&id_zero, &mut [0; 512], &mut [0; 768]),
        Err(LoopbackError::InvalidRequestEnvelope)
    );
    let response_flags = frame(MessageType::RESET_VM, 9, FLAG_IS_RESPONSE, &[]);
    assert_eq!(
        board.handle_raw_frame(&response_flags, &mut [0; 512], &mut [0; 768]),
        Err(LoopbackError::InvalidRequestEnvelope)
    );
    let reset_body = frame(MessageType::RESET_VM, 11, 0, &[1]);
    assert_error(
        &exchange(&mut board, &reset_body).unwrap(),
        11,
        0x0001,
        "invalid frame",
    );
    let mut bad_crc = ping.clone();
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0x80;
    assert_eq!(
        board.handle_raw_frame(&bad_crc, &mut [0; 512], &mut [0; 768]),
        Err(LoopbackError::Protocol(ProtocolError::BadCrc))
    );
    let vendor = frame(MessageType(0x80), 10, 0, &[]);
    assert_error(
        &exchange(&mut board, &vendor).unwrap(),
        10,
        0x0003,
        "unsupported message",
    );
}

fn upload_fixture(board: &mut LoopbackBoard<512, 8, 8>, id: u16, module: &[u8], crc32: u32) {
    let mut payload = [0; 512];
    let mut raw = [0; 768];
    let begin_len = encode_program_begin(
        &ProgramBegin {
            program_id: id,
            format: ProgramFormat::BvmModule,
            total_len: module.len() as u32,
            program_crc32: crc32,
        },
        &mut payload,
    )
    .unwrap();
    let begin = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 20,
            payload: &payload[..begin_len],
        },
        &mut raw,
    )
    .unwrap();
    let reply = exchange(board, &raw[..begin]).unwrap();
    let response = decode_frame(&reply).unwrap();
    assert_eq!(response.flags, 0x02);
    assert_eq!(response.request_id, 20);
    assert_eq!(response.message_type, MessageType::PROGRAM_BEGIN);
    assert_eq!(response.payload, &payload[..begin_len]);

    let chunk_len = encode_program_chunk(
        &ProgramChunk {
            program_id: id,
            offset: 0,
            bytes: module,
        },
        &mut payload,
    )
    .unwrap();
    let chunk = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 21,
            payload: &payload[..chunk_len],
        },
        &mut raw,
    )
    .unwrap();
    let reply = exchange(board, &raw[..chunk]).unwrap();
    let response = decode_frame(&reply).unwrap();
    assert_eq!(response.flags, 0x02);
    assert_eq!(response.request_id, 21);
    assert_eq!(response.message_type, MessageType::PROGRAM_CHUNK);
    assert_eq!(response.payload, &payload[..chunk_len]);

    let end_len = encode_program_end(&ProgramEnd { program_id: id }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 22,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    let reply = exchange(board, &raw[..end]).unwrap();
    let response = decode_frame(&reply).unwrap();
    assert_eq!(response.flags, 0x02);
    assert_eq!(response.request_id, 22);
    assert_eq!(response.message_type, MessageType::PROGRAM_END);
    assert_eq!(response.payload, &payload[..end_len]);
}

#[test]
fn public_upload_errors_preserve_hal_and_distinguish_invalid_bytecode() {
    let mut board = LoopbackBoard::<512, 8, 8>::default();
    assert_eq!(independent_crc32(HALT), 0xadc6_184d);
    assert_eq!(independent_crc32(INVALID_STACK), 0x90a6_31fd);
    assert_eq!(independent_crc32(PARSE_ERROR), 0xff00_0000);
    upload_fixture(&mut board, 1, HALT, 0xadc6_184d);
    let before = board.fake_hal().clone();
    let mut payload = [0; 512];
    let mut raw = [0; 768];
    let begin_len = encode_program_begin(
        &ProgramBegin {
            program_id: 2,
            format: ProgramFormat::BvmModule,
            total_len: INVALID_STACK.len() as u32,
            program_crc32: 0x90a6_31fd,
        },
        &mut payload,
    )
    .unwrap();
    let begin = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 30,
            payload: &payload[..begin_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..begin]).unwrap();
    let chunk_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 2,
            offset: 0,
            bytes: INVALID_STACK,
        },
        &mut payload,
    )
    .unwrap();
    let chunk = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 31,
            payload: &payload[..chunk_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..chunk]).unwrap();
    let end_len = encode_program_end(&ProgramEnd { program_id: 2 }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 32,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..end]).unwrap(),
        32,
        INVALID_BYTECODE,
        "invalid bytecode",
    );

    let begin_len = encode_program_begin(
        &ProgramBegin {
            program_id: 3,
            format: ProgramFormat::BvmModule,
            total_len: 1,
            program_crc32: 0xff00_0000,
        },
        &mut payload,
    )
    .unwrap();
    let begin = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 33,
            payload: &payload[..begin_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..begin]).unwrap();
    let chunk_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 3,
            offset: 0,
            bytes: PARSE_ERROR,
        },
        &mut payload,
    )
    .unwrap();
    let chunk = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 34,
            payload: &payload[..chunk_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..chunk]).unwrap();
    let end_len = encode_program_end(&ProgramEnd { program_id: 3 }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 35,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..end]).unwrap(),
        35,
        INVALID_BYTECODE,
        "invalid bytecode",
    );
    assert_eq!(board.fake_hal(), &before);
}

#[test]
fn public_upload_boundaries_and_short_output_have_exact_errors() {
    let mut board = LoopbackBoard::<512, 8, 8>::default();
    let mut payload = [0; 512];
    let mut raw = [0; 768];
    let begin_len = encode_program_begin(
        &ProgramBegin {
            program_id: 4,
            format: ProgramFormat::BvmModule,
            total_len: 513,
            program_crc32: 0,
        },
        &mut payload,
    )
    .unwrap();
    let begin = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 40,
            payload: &payload[..begin_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..begin]).unwrap(),
        40,
        0x0004,
        "payload too large",
    );

    let chunk_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 4,
            offset: 0,
            bytes: HALT,
        },
        &mut payload,
    )
    .unwrap();
    let chunk = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 41,
            payload: &payload[..chunk_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..chunk]).unwrap(),
        41,
        0x0200,
        "invalid program",
    );

    let end_len = encode_program_end(&ProgramEnd { program_id: 4 }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 42,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..end]).unwrap(),
        42,
        0x0200,
        "invalid program",
    );

    let begin_len = encode_program_begin(
        &ProgramBegin {
            program_id: 5,
            format: ProgramFormat::BvmModule,
            total_len: HALT.len() as u32,
            program_crc32: 0,
        },
        &mut payload,
    )
    .unwrap();
    let begin = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 44,
            payload: &payload[..begin_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..begin]).unwrap();
    let wrong_id_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 6,
            offset: 0,
            bytes: HALT,
        },
        &mut payload,
    )
    .unwrap();
    let wrong_id = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 45,
            payload: &payload[..wrong_id_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..wrong_id]).unwrap(),
        45,
        0x0200,
        "invalid program",
    );
    let offset_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 5,
            offset: 99,
            bytes: HALT,
        },
        &mut payload,
    )
    .unwrap();
    let offset = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 46,
            payload: &payload[..offset_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..offset]).unwrap(),
        46,
        0x0004,
        "payload too large",
    );

    let end_len = encode_program_end(&ProgramEnd { program_id: 5 }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 47,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..end]).unwrap(),
        47,
        0x0200,
        "invalid program",
    );
    let valid_chunk_len = encode_program_chunk(
        &ProgramChunk {
            program_id: 5,
            offset: 0,
            bytes: HALT,
        },
        &mut payload,
    )
    .unwrap();
    let valid_chunk = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_CHUNK,
            request_id: 48,
            payload: &payload[..valid_chunk_len],
        },
        &mut raw,
    )
    .unwrap();
    exchange(&mut board, &raw[..valid_chunk]).unwrap();
    let end_len = encode_program_end(&ProgramEnd { program_id: 5 }, &mut payload).unwrap();
    let end = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::PROGRAM_END,
            request_id: 49,
            payload: &payload[..end_len],
        },
        &mut raw,
    )
    .unwrap();
    assert_error(
        &exchange(&mut board, &raw[..end]).unwrap(),
        49,
        0x0200,
        "invalid program",
    );

    let ping = frame(MessageType::PING, 43, 0, &[]);
    let mut tiny = [0; 1];
    assert_eq!(
        board.handle_raw_frame(&ping, &mut [0; 512], &mut tiny),
        Err(LoopbackError::Protocol(ProtocolError::OutputTooSmall))
    );
}

#[test]
fn public_run_and_reset_frames_report_ids_status_and_empty_cleanup() {
    let mut board = LoopbackBoard::<512, 8, 8>::default();
    upload_fixture(&mut board, 9, BLINK_MODULE, 0xbad6_949e);
    let mut payload = [0; 512];
    let mut raw = [0; 768];
    let run_len = encode_run_request(
        &RunRequest {
            program_id: 9,
            flags: 0,
            instruction_budget: 3,
            time_budget_ms: 0,
        },
        &mut payload,
    )
    .unwrap();
    let run = encode_frame(
        &Frame {
            flags: 0,
            message_type: MessageType::RUN,
            request_id: 50,
            payload: &payload[..run_len],
        },
        &mut raw,
    )
    .unwrap();
    let run_response = exchange(&mut board, &raw[..run]).unwrap();
    let run_frame = decode_frame(&run_response).unwrap();
    assert_eq!(run_frame.request_id, 50);
    assert_eq!(run_frame.flags, 0x02);
    assert_eq!(run_frame.message_type, MessageType::RUN_REPORT);
    let (report, decoder) = decode_run_report_header(run_frame.payload).unwrap();
    assert_eq!(decoder.finish(), Ok(()));
    assert_eq!(report.program_id, 9);
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.instructions_executed, 8);
    assert_eq!(report.elapsed_ms, 250);
    // A foreground budget stop ends the run, which releases its pin before
    // the report (BVM22); RESET_VM then finds nothing left to close.
    assert_eq!(report.stack_depth, 0);
    assert_eq!(report.open_handles, 0);
    assert_eq!(report.return_count, 0);
    let reset = frame(MessageType::RESET_VM, 51, 0, &[]);
    let reset_response = exchange(&mut board, &reset).unwrap();
    let reset_frame = decode_frame(&reset_response).unwrap();
    assert_eq!(reset_frame.request_id, 51);
    assert_eq!(reset_frame.flags, 0x02);
    assert_eq!(reset_frame.message_type, MessageType::RESET_VM);
    assert!(reset_frame.payload.is_empty());
    let events = board.fake_hal().events();
    assert_eq!(
        events.first(),
        Some(&FakeEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
            token: 1,
        })
    );
    assert_eq!(events.last(), Some(&FakeEvent::GpioClose { token: 1 }));
    assert_eq!(events.len(), 4);
}
// Successor external tests for the frozen public loopback test source.
//
// Compose this module after `luna-loopback-public-tests-v22.rs`; it uses only
// public board/protocol APIs and literal malformed-command fixtures.

#[cfg(test)]
mod public_malformed_command_successor {
    use super::{upload_fixture, HALT};
    use board_vm_loopback::{LoopbackBoard, LoopbackError};
    use board_vm_protocol::{
        decode_caps_report_header, decode_error_payload, decode_frame, decode_hello_ack,
        decode_run_report_header, encode_frame, Frame, MessageType, ProtocolError,
        FLAG_RESPONSE_REQUIRED,
    };

    fn request(message_type: MessageType, request_id: u16, payload: &[u8]) -> Vec<u8> {
        let mut out = [0u8; 768];
        let len = encode_frame(
            &Frame {
                flags: FLAG_RESPONSE_REQUIRED,
                message_type,
                request_id,
                payload,
            },
            &mut out,
        )
        .unwrap();
        out[..len].to_vec()
    }

    fn assert_invalid_frame(response: &[u8], request_id: u16) {
        let frame = decode_frame(response).unwrap();
        assert_eq!(frame.flags, 0x06);
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(frame.request_id, request_id);
        let error = decode_error_payload(frame.payload).unwrap();
        assert_eq!(error.request_id, request_id);
        assert_eq!(error.program_id, 0xffff);
        assert_eq!(error.bytecode_offset, 0xffff_ffff);
        assert_eq!(error.code, 0x0001);
        assert_eq!(error.message, "invalid frame");
    }

    fn exchange(
        board: &mut LoopbackBoard<512, 8, 8>,
        request: &[u8],
        payload_out: &mut [u8],
    ) -> Result<Vec<u8>, LoopbackError> {
        let mut response = [0u8; 768];
        let len = board.handle_raw_frame(request, payload_out, &mut response)?;
        Ok(response[..len].to_vec())
    }

    fn assert_unchanged_invalid(
        board: &mut LoopbackBoard<512, 8, 8>,
        message_type: MessageType,
        request_id: u16,
        payload: &[u8],
    ) {
        let before = board.fake_hal().clone();
        let raw = request(message_type, request_id, payload);
        let response = exchange(board, &raw, &mut [0u8; 512]).unwrap();
        assert_invalid_frame(&response, request_id);
        assert_eq!(board.fake_hal(), &before);
    }

    #[test]
    fn malformed_public_commands_have_exact_errors_and_preserve_hal_state() {
        let mut board = LoopbackBoard::<512, 8, 8>::default();
        assert_unchanged_invalid(&mut board, MessageType::HELLO, 0x601, &[]);
        assert_unchanged_invalid(
            &mut board,
            MessageType::HELLO,
            0x602,
            &[2, 2, 0x00, 0x01, 0, 0, 0],
        );
        assert_unchanged_invalid(&mut board, MessageType::CAPS_QUERY, 0x603, &[1]);
        assert_unchanged_invalid(&mut board, MessageType::PROGRAM_BEGIN, 0x604, &[]);
        assert_unchanged_invalid(&mut board, MessageType::PROGRAM_CHUNK, 0x605, &[]);
        assert_unchanged_invalid(&mut board, MessageType::PROGRAM_END, 0x606, &[]);
        assert_unchanged_invalid(&mut board, MessageType::RUN, 0x607, &[]);
        assert_unchanged_invalid(&mut board, MessageType::STOP, 0x608, &[1]);
        assert_unchanged_invalid(&mut board, MessageType::PING, 0x609, &[1]);

        let before = board.fake_hal().clone();
        let loaded_shape_without_program =
            request(MessageType::RUN, 0x60a, &[1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        let response =
            exchange(&mut board, &loaded_shape_without_program, &mut [0u8; 512]).unwrap();
        let frame = decode_frame(&response).unwrap();
        assert_eq!(frame.flags, 0x06);
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(frame.request_id, 0x60a);
        let error = decode_error_payload(frame.payload).unwrap();
        assert_eq!(error.request_id, 0x60a);
        assert_eq!(error.program_id, 0xffff);
        assert_eq!(error.bytecode_offset, 0xffff_ffff);
        assert_eq!(error.code, 0x0200);
        assert_eq!(error.message, "invalid program");
        assert_eq!(board.fake_hal(), &before);
    }

    #[test]
    fn zero_payload_scratch_and_tiny_frame_output_have_distinct_errors() {
        let mut board = LoopbackBoard::<512, 8, 8>::default();
        for (message_type, request_id, payload) in [
            (MessageType::HELLO, 0x611, &[1, 1, 0, 1, 0, 0, 0][..]),
            (MessageType::CAPS_QUERY, 0x612, &[][..]),
            (MessageType::STOP, 0x613, &[][..]),
        ] {
            let before = board.fake_hal().clone();
            let raw = request(message_type, request_id, payload);
            let mut response = [0u8; 768];
            let len = board
                .handle_raw_frame(&raw, &mut [], &mut response)
                .unwrap();
            assert_invalid_frame(&response[..len], request_id);
            assert_eq!(board.fake_hal(), &before);
        }

        let before = board.fake_hal().clone();
        let raw = request(MessageType::PING, 0x614, &[1]);
        assert_eq!(
            board.handle_raw_frame(&raw, &mut [0u8; 512], &mut [0u8; 1]),
            Err(LoopbackError::Protocol(ProtocolError::OutputTooSmall))
        );
        assert_eq!(board.fake_hal(), &before);
    }

    #[test]
    fn valid_hello_caps_and_halt_run_replies_are_public_and_exact() {
        let mut board = LoopbackBoard::<512, 8, 8>::default();
        let hello = request(MessageType::HELLO, 0x621, &[1, 1, 0, 1, 0, 0, 0]);
        let hello_reply = exchange(&mut board, &hello, &mut [0u8; 512]).unwrap();
        let hello_frame = decode_frame(&hello_reply).unwrap();
        assert_eq!(hello_frame.flags, 0x02);
        assert_eq!(hello_frame.request_id, 0x621);
        assert_eq!(hello_frame.message_type, MessageType::HELLO_ACK);
        let ack = decode_hello_ack(hello_frame.payload).unwrap();
        assert_eq!(ack.selected_version, 1);
        assert_eq!(ack.host_nonce, 1);
        assert_eq!(ack.board_nonce, 0xB04D_1001);
        assert_eq!(ack.max_frame_payload, 256);

        let caps = request(MessageType::CAPS_QUERY, 0x622, &[]);
        let caps_reply = exchange(&mut board, &caps, &mut [0u8; 512]).unwrap();
        let caps_frame = decode_frame(&caps_reply).unwrap();
        assert_eq!(caps_frame.flags, 0x02);
        assert_eq!(caps_frame.request_id, 0x622);
        assert_eq!(caps_frame.message_type, MessageType::CAPS_REPORT);
        let (header, mut decoder) = decode_caps_report_header(caps_frame.payload).unwrap();
        assert_eq!(header.max_program_bytes, 512);
        assert_eq!(header.max_stack_values, 8);
        assert_eq!(header.max_handles, 8);
        assert!(!header.supports_store_program);
        assert_eq!(header.capability_count, 6);
        for _ in 0..header.capability_count {
            decoder.read_capability_descriptor().unwrap();
        }
        assert_eq!(decoder.finish(), Ok(()));

        upload_fixture(&mut board, 7, HALT, 0xadc6_184d);
        let zero_scratch_run = request(MessageType::RUN, 0x623, &[7, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut zero_response = [0u8; 768];
        let zero_len = board
            .handle_raw_frame(&zero_scratch_run, &mut [], &mut zero_response)
            .unwrap();
        assert_invalid_frame(&zero_response[..zero_len], 0x623);

        let run = request(MessageType::RUN, 0x624, &[7, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        let run_reply = exchange(&mut board, &run, &mut [0u8; 512]).unwrap();
        let run_frame = decode_frame(&run_reply).unwrap();
        assert_eq!(run_frame.request_id, 0x624);
        assert_eq!(run_frame.flags, 0x02);
        assert_eq!(run_frame.message_type, MessageType::RUN_REPORT);
        let (report, decoder) = decode_run_report_header(run_frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.program_id, 7);
        assert_eq!(report.status, board_vm_protocol::RunStatus::Halted);
        assert_eq!(report.instructions_executed, 1);
        assert_eq!(report.elapsed_ms, 0);
        assert_eq!(report.stack_depth, 0);
        assert_eq!(report.open_handles, 0);
        assert_eq!(report.return_count, 0);
    }
}
#[cfg(test)]
mod public_runtime_rejection_successor {
    use super::{exchange, frame, upload_fixture};
    use board_vm_loopback::{FakeEvent, LoopbackBoard};
    use board_vm_protocol::{
        decode_error_payload, decode_frame, decode_run_report_header, encode_run_request,
        MessageType, RunRequest, RunStatus,
    };

    const TYPE_MISMATCH_MODULE: &[u8] = &[
        0x42, 0x56, 0x4d, 0x31, 0x01, 0x00, 0x01, 0x00, 0x06, 0x15, 0xfa, 0x00, 0x40, 0x10, 0x00,
        0x00,
    ];
    const TYPE_MISMATCH_CRC32: u32 = 0x717f_4781;
    const POSITIVE_SLEEP_MODULE: &[u8] = &[
        0x42, 0x56, 0x4d, 0x31, 0x01, 0x00, 0x01, 0x00, 0x06, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x00,
        0x00,
    ];
    const POSITIVE_SLEEP_CRC32: u32 = 0x12af_72bb;

    fn run_request(board: &mut LoopbackBoard<512, 8, 8>, request_id: u16, program_id: u16) {
        let mut payload = [0u8; 32];
        let payload_len = encode_run_request(
            &RunRequest {
                program_id,
                flags: 0,
                instruction_budget: 3,
                time_budget_ms: 0,
            },
            &mut payload,
        )
        .unwrap();
        let request = frame(MessageType::RUN, request_id, 0, &payload[..payload_len]);
        let reply = exchange(board, &request).unwrap();
        let response = decode_frame(&reply).unwrap();
        assert_eq!(response.flags, 0x06);
        assert_eq!(response.message_type, MessageType::ERROR);
        assert_eq!(response.request_id, request_id);
        let error = decode_error_payload(response.payload).unwrap();
        assert_eq!(error.request_id, request_id);
        assert_eq!(error.code, 0x0200);
        assert_eq!(error.message, "runtime rejected program");
        assert_eq!(error.program_id, 0xffff);
        assert_eq!(error.bytecode_offset, 0xffff_ffff);
    }

    #[test]
    fn public_wire_runtime_type_rejection_has_exact_error_reset_and_positive_recovery() {
        let mut board = LoopbackBoard::<512, 8, 8>::default();

        assert_eq!(
            super::independent_crc32(TYPE_MISMATCH_MODULE),
            TYPE_MISMATCH_CRC32
        );
        upload_fixture(&mut board, 8, TYPE_MISMATCH_MODULE, TYPE_MISMATCH_CRC32);
        let before_run_hal = board.fake_hal().clone();
        run_request(&mut board, 0x631, 8);
        assert_eq!(board.fake_hal(), &before_run_hal);
        assert!(board.fake_hal().events().is_empty());
        assert_eq!(board.fake_hal().now_ms(), 0);

        let reset = frame(MessageType::RESET_VM, 0x632, 0, &[]);
        let reset_reply = exchange(&mut board, &reset).unwrap();
        let reset_frame = decode_frame(&reset_reply).unwrap();
        assert_eq!(reset_frame.flags, 0x02);
        assert_eq!(reset_frame.message_type, MessageType::RESET_VM);
        assert_eq!(reset_frame.request_id, 0x632);
        assert!(reset_frame.payload.is_empty());
        assert!(board.fake_hal().events().is_empty());
        assert_eq!(board.fake_hal().now_ms(), 0);

        assert_eq!(
            super::independent_crc32(POSITIVE_SLEEP_MODULE),
            POSITIVE_SLEEP_CRC32
        );
        upload_fixture(&mut board, 9, POSITIVE_SLEEP_MODULE, POSITIVE_SLEEP_CRC32);
        let run_request_id = 0x633;
        let mut payload = [0u8; 32];
        let payload_len = encode_run_request(
            &RunRequest {
                program_id: 9,
                flags: 0,
                instruction_budget: 3,
                time_budget_ms: 0,
            },
            &mut payload,
        )
        .unwrap();
        let run = frame(MessageType::RUN, run_request_id, 0, &payload[..payload_len]);
        let run_reply = exchange(&mut board, &run).unwrap();
        let run_frame = decode_frame(&run_reply).unwrap();
        assert_eq!(run_frame.flags, 0x02);
        assert_eq!(run_frame.message_type, MessageType::RUN_REPORT);
        assert_eq!(run_frame.request_id, run_request_id);
        let (report, decoder) = decode_run_report_header(run_frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.program_id, 9);
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.instructions_executed, 3);
        assert_eq!(report.elapsed_ms, 250);
        assert_eq!(report.stack_depth, 0);
        assert_eq!(report.open_handles, 0);
        assert_eq!(report.return_count, 0);
        assert_eq!(board.fake_hal().events(), &[FakeEvent::SleepMs(250)]);
        assert_eq!(board.fake_hal().now_ms(), 250);
    }
}
