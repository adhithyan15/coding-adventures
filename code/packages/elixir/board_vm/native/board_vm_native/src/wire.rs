//! # The wire: BVM01 request frames out, decoded responses in
//!
//! `encode_request` and `decode_response` run on dirty CPU schedulers. Each
//! handles at most one ~70 KB frame, but that is still more than a normal
//! scheduler should spend: a `PROGRAM_BEGIN` checksums a module of up to
//! 1 MiB, and a peer's 65 KB report of minimal entries takes ~5 ms to
//! decode. `encode_frame` (further down) stays normal: it encodes one
//! caller-built frame, ~0.6 ms at the 65,535-byte payload limit:
//!
//! * `encode_request(next_request_id, request)` builds one request frame with
//!   the shared language core (`build_*_wire_frame`). For `PING` and
//!   `RESET_VM`, which the language core does not build, it uses
//!   `board-vm-host`'s `HostSession` and `board-vm-protocol`'s
//!   `encode_wire_frame`, the same pieces the language core is made of.
//! * `decode_response(wire)` is `decode_wire_response`, with the result
//!   turned into maps and tagged tuples.
//!
//! ## Request ids without shared state
//!
//! The language core's session is nothing but the next request id. Rather
//! than keep it in a native resource (which two processes could race on),
//! Elixir holds the number: each call takes `next_request_id` and returns
//! the id it used plus the one to use next. The wrap rule (skip 0) is
//! Rust's.
//!
//! ## What a correct echo looks like
//!
//! An upload is acknowledged by echoes: the board answers `PROGRAM_BEGIN`
//! with the same program id, length and CRC-32. Rather than have Elixir
//! compute a CRC, `encode_request` decodes its *own* frame with the same
//! decoder it uses for replies and returns that body as `expect`. A reply is
//! a correct echo exactly when its decoded body equals `expect`.

use board_vm_host::{HostError, HostSession};
use board_vm_language_core::{
    build_caps_query_wire_frame, build_hello_wire_frame, build_program_begin_wire_frame,
    build_program_chunk_wire_frame, build_program_end_wire_frame, build_run_wire_frame,
    build_stop_wire_frame, decode_raw_response, decode_wire_response, BoardVmLanguageSession,
    BuiltWireFrame, DecodedLanguageResponseBody, LanguageCoreError, LanguageValue,
};
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame as encode_raw_frame, encode_wire_frame, Frame,
    MessageType, ProtocolError, RunStatus,
    CAP_FLAG_BYTECODE_CALLABLE, FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};
use erl_nif_bridge::{ErlNifEnv, ERL_NIF_TERM};

use crate::bytecode::{module_error_term, validate_error_term, MAX_MODULE_BYTES};
use crate::terms::*;

/// Largest wire frame either NIF handles. A BVM01 payload length is a `u16`,
/// so a raw frame is at most 65,535 + 10 bytes, and COBS adds one byte in
/// 254 plus the delimiter: about 66,060. 70,000 leaves room and no more.
pub const MAX_WIRE_BYTES: usize = 70_000;
/// Longest host name in a HELLO.
const MAX_HOST_NAME: usize = 255;
/// Largest chunk of program bytes in one PROGRAM_CHUNK.
const MAX_CHUNK: usize = u16::MAX as usize;

const MESSAGE_NAMES: [(u8, &str); 22] = [
    (0x01, "hello"),
    (0x02, "hello_ack"),
    (0x03, "caps_query"),
    (0x04, "caps_report"),
    (0x05, "program_begin"),
    (0x06, "program_chunk"),
    (0x07, "program_end"),
    (0x08, "run"),
    (0x09, "run_report"),
    (0x0A, "stop"),
    (0x0B, "reset_vm"),
    (0x0C, "store_program"),
    (0x0D, "run_stored"),
    (0x0E, "read_state"),
    (0x0F, "state_report"),
    (0x10, "subscribe"),
    (0x11, "event"),
    (0x12, "log"),
    (0x13, "error"),
    (0x14, "ping"),
    (0x15, "pong"),
    (0x16, "bootloader_reboot"),
];

/// A message type as an atom when BVM01 names it, else its number.
pub unsafe fn message_type_term(env: ErlNifEnv, message_type: MessageType) -> ERL_NIF_TERM {
    match MESSAGE_NAMES.iter().find(|(code, _)| *code == message_type.0) {
        Some((_, name)) => make_atom(env, name),
        None => make_int(env, message_type.0 as i64),
    }
}

pub unsafe fn protocol_error_term(env: ErlNifEnv, error: ProtocolError) -> ERL_NIF_TERM {
    let with = |name: &str, n: u8| tagged(env, name, make_int(env, n as i64));
    match error {
        ProtocolError::OutputTooSmall => make_atom(env, "output_too_small"),
        ProtocolError::InputTooShort => make_atom(env, "input_too_short"),
        ProtocolError::MissingTerminator => make_atom(env, "missing_terminator"),
        ProtocolError::InvalidCobs => make_atom(env, "invalid_cobs"),
        ProtocolError::TruncatedUleb => make_atom(env, "truncated_uleb"),
        ProtocolError::UlebOverflow => make_atom(env, "uleb_overflow"),
        ProtocolError::PayloadTooLarge => make_atom(env, "payload_too_large"),
        ProtocolError::PayloadLengthMismatch => make_atom(env, "payload_length_mismatch"),
        ProtocolError::BadCrc => make_atom(env, "bad_crc"),
        ProtocolError::UnsupportedVersion(v) => with("unsupported_version", v),
        ProtocolError::ReservedFlags(f) => with("reserved_flags", f),
        ProtocolError::UnsupportedValue(v) => with("unsupported_value", v),
        ProtocolError::InvalidBool(b) => with("invalid_bool", b),
        ProtocolError::InvalidUtf8 => make_atom(env, "invalid_utf8"),
        ProtocolError::TrailingBytes => make_atom(env, "trailing_bytes"),
    }
}

/// Language-core errors. Only the variants a frame builder or decoder can
/// return are named; the Bluetooth and transport ones cannot occur here.
pub unsafe fn core_error_term(env: ErlNifEnv, error: LanguageCoreError) -> ERL_NIF_TERM {
    match error {
        LanguageCoreError::Protocol(e) => protocol_error_term(env, e),
        LanguageCoreError::OutputTooSmall => make_atom(env, "output_too_small"),
        LanguageCoreError::InvalidUtf8 => make_atom(env, "invalid_utf8"),
        LanguageCoreError::ValueTooLarge => make_atom(env, "value_too_large"),
        LanguageCoreError::RunReturnCountNotRepresentable => {
            make_atom(env, "run_return_count_not_representable")
        }
        LanguageCoreError::RunReturnCountExceedsPayload => {
            make_atom(env, "run_return_count_exceeds_payload")
        }
        LanguageCoreError::RunReturnReservationFailed => {
            make_atom(env, "run_return_reservation_failed")
        }
        LanguageCoreError::Host(e) => tagged(env, "host", host_error_term(env, e)),
        _ => make_atom(env, "language_core_error"),
    }
}

unsafe fn host_error_term(env: ErlNifEnv, error: HostError) -> ERL_NIF_TERM {
    match error {
        HostError::OutputTooSmall => make_atom(env, "output_too_small"),
        HostError::Protocol(e) => protocol_error_term(env, e),
        HostError::Module(e) => tagged(env, "module", module_error_term(env, e)),
        HostError::Validate(e) => tagged(env, "validate", validate_error_term(env, e)),
        HostError::ProgramTooLarge => make_atom(env, "program_too_large"),
        HostError::JumpOutOfRange => make_atom(env, "jump_out_of_range"),
        HostError::InvalidGpioReadMode(m) => {
            tagged(env, "invalid_gpio_read_mode", make_int(env, m as i64))
        }
    }
}

pub fn run_status_atom(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Halted => "halted",
        RunStatus::Running => "running",
        RunStatus::Stopped => "stopped",
        RunStatus::BudgetExceeded => "budget_exceeded",
        RunStatus::Faulted => "faulted",
    }
}

unsafe fn value_term(env: ErlNifEnv, value: &LanguageValue) -> ERL_NIF_TERM {
    let pair = |kind: &str, v: ERL_NIF_TERM| make_tuple(env, &[make_atom(env, kind), v]);
    match value {
        LanguageValue::Unit => pair("unit", make_atom(env, "nil")),
        LanguageValue::Bool(b) => pair("bool", make_bool(env, *b)),
        LanguageValue::U8(n) => pair("u8", make_int(env, *n as i64)),
        LanguageValue::U16(n) => pair("u16", make_int(env, *n as i64)),
        LanguageValue::U32(n) => pair("u32", make_int(env, *n as i64)),
        LanguageValue::I16(n) => pair("i16", make_int(env, *n as i64)),
        LanguageValue::Handle(n) => pair("handle", make_int(env, *n as i64)),
        LanguageValue::Bytes(bytes) => pair("bytes", make_binary(env, bytes)),
        LanguageValue::String(s) => pair("string", make_binary(env, s.as_bytes())),
    }
}

/// `{kind, map}` for a decoded body.
pub unsafe fn body_term(env: ErlNifEnv, body: &DecodedLanguageResponseBody) -> ERL_NIF_TERM {
    let int = |n: i64| make_int(env, n);
    let text = |s: &str| make_binary(env, s.as_bytes());
    let (kind, map) = match body {
        DecodedLanguageResponseBody::HelloAck(ack) => (
            "hello_ack",
            make_atom_map(
                env,
                &[
                    ("selected_version", int(ack.selected_version as i64)),
                    ("board_name", text(&ack.board_name)),
                    ("runtime_name", text(&ack.runtime_name)),
                    ("host_nonce", int(ack.host_nonce as i64)),
                    ("board_nonce", int(ack.board_nonce as i64)),
                    ("max_frame_payload", int(ack.max_frame_payload as i64)),
                ],
            ),
        ),
        DecodedLanguageResponseBody::CapsReport(caps) => {
            let capabilities: Vec<ERL_NIF_TERM> = caps
                .capabilities
                .iter()
                .map(|c| {
                    make_atom_map(
                        env,
                        &[
                            ("id", int(c.id as i64)),
                            ("version", int(c.version as i64)),
                            ("flags", int(c.flags as i64)),
                            ("name", text(&c.name)),
                            (
                                "bytecode_callable",
                                make_bool(env, c.flags & CAP_FLAG_BYTECODE_CALLABLE != 0),
                            ),
                        ],
                    )
                })
                .collect();
            (
                "caps_report",
                make_atom_map(
                    env,
                    &[
                        ("board_id", text(&caps.board_id)),
                        ("runtime_id", text(&caps.runtime_id)),
                        ("max_program_bytes", int(caps.max_program_bytes as i64)),
                        ("max_stack_values", int(caps.max_stack_values as i64)),
                        ("max_handles", int(caps.max_handles as i64)),
                        ("supports_store_program", make_bool(env, caps.supports_store_program)),
                        ("capabilities", make_list_of(env, &capabilities)),
                    ],
                ),
            )
        }
        DecodedLanguageResponseBody::ProgramBegin(begin) => (
            "program_begin",
            make_atom_map(
                env,
                &[
                    ("program_id", int(begin.program_id as i64)),
                    ("format", make_atom(env, "bvm_module")),
                    ("total_len", int(begin.total_len as i64)),
                    ("program_crc32", int(begin.program_crc32 as i64)),
                ],
            ),
        ),
        DecodedLanguageResponseBody::ProgramChunk(chunk) => (
            "program_chunk",
            make_atom_map(
                env,
                &[
                    ("program_id", int(chunk.program_id as i64)),
                    ("offset", int(chunk.offset as i64)),
                    ("len", int(chunk.len as i64)),
                ],
            ),
        ),
        DecodedLanguageResponseBody::ProgramEnd(end) => (
            "program_end",
            make_atom_map(env, &[("program_id", int(end.program_id as i64))]),
        ),
        DecodedLanguageResponseBody::RunReport(report) => {
            let returns: Vec<ERL_NIF_TERM> =
                report.returns.iter().map(|v| value_term(env, v)).collect();
            (
                "run_report",
                make_atom_map(
                    env,
                    &[
                        ("program_id", int(report.program_id as i64)),
                        ("status", make_atom(env, run_status_atom(report.status))),
                        ("instructions_executed", int(report.instructions_executed as i64)),
                        ("elapsed_ms", int(report.elapsed_ms as i64)),
                        ("stack_depth", int(report.stack_depth as i64)),
                        ("open_handles", int(report.open_handles as i64)),
                        ("returns", make_list_of(env, &returns)),
                    ],
                ),
            )
        }
        DecodedLanguageResponseBody::Error(e) => (
            "error",
            make_atom_map(
                env,
                &[
                    ("code", int(e.code as i64)),
                    ("request_id", int(e.request_id as i64)),
                    ("program_id", int(e.program_id as i64)),
                    ("bytecode_offset", int(e.bytecode_offset as i64)),
                    ("message", text(&e.message)),
                ],
            ),
        ),
        DecodedLanguageResponseBody::Raw => ("raw", make_atom(env, "nil")),
    };
    make_tuple(env, &[make_atom(env, kind), map])
}

/// The header fields every decoded frame has, plus `body`.
unsafe fn response_term(
    env: ErlNifEnv,
    request_id: u16,
    message_type: MessageType,
    flags: u8,
    body: ERL_NIF_TERM,
    payload: &[u8],
) -> ERL_NIF_TERM {
    make_atom_map(
        env,
        &[
            ("request_id", make_int(env, request_id as i64)),
            ("message_type", message_type_term(env, message_type)),
            ("flags", make_int(env, flags as i64)),
            ("response_required", make_bool(env, flags & FLAG_RESPONSE_REQUIRED != 0)),
            ("is_response", make_bool(env, flags & FLAG_IS_RESPONSE != 0)),
            ("is_error", make_bool(env, flags & FLAG_IS_ERROR_RESPONSE != 0)),
            ("body", body),
            ("payload", make_binary(env, payload)),
        ],
    )
}

/// `decode_response(wire)`.
///
/// Decoding happens in two layers, and a failure in the second keeps the
/// first. COBS, CRC, version and length (`decode_frame`) must succeed, or
/// the result is `{:error, reason}`: nothing about the frame can be trusted.
/// When the *payload* is malformed (`decode_raw_response` fails), the
/// header is still returned, with `body: {:malformed, reason}`. BVM01's
/// session rules check the id, flags and type before they look at a body,
/// and the host must report the same error a board conversation would.
pub unsafe fn decode_response(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let wire = get_binary(env, argv[0], MAX_WIRE_BYTES)?;
    // A raw frame is never longer than the COBS text it came from.
    let mut raw = vec![0u8; wire.len().max(1)];
    let raw_len = match decode_wire_frame(wire, &mut raw) {
        Ok(len) => len,
        Err(e) => return Ok(error(env, protocol_error_term(env, e))),
    };
    let raw = &raw[..raw_len];
    let (header, payload) = match decode_frame(raw) {
        Ok(frame) => ((frame.request_id, frame.message_type, frame.flags), frame.payload),
        Err(e) => return Ok(error(env, protocol_error_term(env, e))),
    };
    let body = match decode_raw_response(raw) {
        Ok(decoded) => match &decoded.body {
            DecodedLanguageResponseBody::Raw => make_tuple(
                env,
                &[make_atom(env, "raw"), make_int(env, decoded.payload_len as i64)],
            ),
            other => body_term(env, other),
        },
        Err(e) => tagged(env, "malformed", core_error_term(env, e)),
    };
    Ok(ok(env, response_term(env, header.0, header.1, header.2, body, payload)))
}

/// Room for a wire frame carrying `payload` bytes: header and CRC, then the
/// COBS overhead and delimiter, doubled for comfort. Bounded by the caller's
/// input bounds, so at most a few hundred kilobytes.
fn wire_room(payload: usize) -> usize {
    (payload + 64) * 2
}

/// `PING` and `RESET_VM` through `board-vm-host` (the language core has no
/// builder for them).
fn host_empty_frame(
    next: u16,
    ping: bool,
) -> Result<(BuiltWireFrame, Vec<u8>, u16), LanguageCoreError> {
    let mut host = HostSession::with_next_request_id(next);
    let mut raw = [0u8; 32];
    let written = if ping {
        host.ping_frame(&mut raw)?
    } else {
        host.reset_vm_frame(&mut raw)?
    };
    let mut wire = vec![0u8; 64];
    let len = encode_wire_frame(&raw[..written.len], &mut wire)?;
    wire.truncate(len);
    Ok((
        BuiltWireFrame {
            request_id: written.request_id,
            len,
        },
        wire,
        host.next_request_id(),
    ))
}

/// `encode_request(next_request_id, request)`.
pub unsafe fn encode_request(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let next = get_u16(env, argv[0])?;
    let request = argv[1];
    let mut session = BoardVmLanguageSession::with_next_request_id(next);

    // Atom requests carry no arguments.
    if let Ok(name) = get_atom(env, request) {
        let built = match name.as_str() {
            "caps_query" => {
                let mut wire = vec![0u8; 64];
                build_caps_query_wire_frame(&mut session, &mut wire)
                    .map(|b| (b, wire, session.next_request_id()))
            }
            "stop" => {
                let mut wire = vec![0u8; 64];
                build_stop_wire_frame(&mut session, &mut wire).map(|b| (b, wire, session.next_request_id()))
            }
            "ping" => host_empty_frame(next, true),
            "reset_vm" => host_empty_frame(next, false),
            _ => return Err(Badarg),
        };
        return Ok(finish(env, built));
    }

    let elements = get_any_tuple(env, request)?;
    let (tag, args) = elements.split_first().ok_or(Badarg)?;
    let built = match (get_atom(env, *tag)?.as_str(), args) {
        ("hello", [name, nonce]) => {
            let name = get_binary(env, *name, MAX_HOST_NAME)?;
            let name = match std::str::from_utf8(name) {
                Ok(name) => name,
                Err(_) => return Ok(error(env, make_atom(env, "invalid_utf8"))),
            };
            let nonce = get_u32(env, *nonce)?;
            let mut wire = vec![0u8; wire_room(name.len())];
            build_hello_wire_frame(&mut session, name, nonce, &mut wire)
                .map(|b| (b, wire, session.next_request_id()))
        }
        ("program_begin", [id, module]) => {
            let id = get_u16(env, *id)?;
            let module = get_binary(env, *module, MAX_MODULE_BYTES)?;
            let mut wire = vec![0u8; wire_room(16)];
            build_program_begin_wire_frame(&mut session, id, module, &mut wire)
                .map(|b| (b, wire, session.next_request_id()))
        }
        ("program_chunk", [id, offset, bytes]) => {
            let id = get_u16(env, *id)?;
            let offset = get_u32(env, *offset)?;
            let bytes = get_binary(env, *bytes, MAX_CHUNK)?;
            let mut wire = vec![0u8; wire_room(bytes.len())];
            build_program_chunk_wire_frame(&mut session, id, offset, bytes, &mut wire)
                .map(|b| (b, wire, session.next_request_id()))
        }
        ("program_end", [id]) => {
            let id = get_u16(env, *id)?;
            let mut wire = vec![0u8; wire_room(8)];
            build_program_end_wire_frame(&mut session, id, &mut wire)
                .map(|b| (b, wire, session.next_request_id()))
        }
        ("run", [id, flags, budget, time]) => {
            let id = get_u16(env, *id)?;
            let flags = get_u8(env, *flags)?;
            let budget = get_u32(env, *budget)?;
            let time = get_u32(env, *time)?;
            let mut wire = vec![0u8; wire_room(16)];
            build_run_wire_frame(&mut session, id, flags, budget, time, &mut wire)
                .map(|b| (b, wire, session.next_request_id()))
        }
        _ => return Err(Badarg),
    };
    Ok(finish(env, built))
}

/// Package a built frame as
/// `{:ok, %{request_id, wire, next_request_id, expect, payload_len}}`.
unsafe fn finish(
    env: ErlNifEnv,
    built: Result<(BuiltWireFrame, Vec<u8>, u16), LanguageCoreError>,
) -> ERL_NIF_TERM {
    let (frame, mut wire, next) = match built {
        Ok(parts) => parts,
        Err(e) => return error(env, core_error_term(env, e)),
    };
    wire.truncate(frame.len);
    // Decode our own request: for the upload messages, its body is exactly
    // what the board's echo must decode to.
    // It also reports the payload length, so a caller can size upload
    // chunks to a board's `max_frame_payload` by measuring, without knowing
    // the payload layout.
    let mut raw = vec![0u8; wire.len().max(1)];
    let (expect, payload_len) = match decode_wire_response(&wire, &mut raw) {
        Ok(decoded) => {
            let expect = match decoded.body {
                DecodedLanguageResponseBody::ProgramBegin(_)
                | DecodedLanguageResponseBody::ProgramChunk(_)
                | DecodedLanguageResponseBody::ProgramEnd(_) => body_term(env, &decoded.body),
                _ => make_atom(env, "nil"),
            };
            (expect, decoded.payload_len)
        }
        // Every frame this crate builds decodes; this arm is unreachable in
        // practice and kept fallible rather than unwrapped.
        Err(_) => (make_atom(env, "nil"), 0),
    };
    ok(
        env,
        make_atom_map(
            env,
            &[
                ("request_id", make_int(env, frame.request_id as i64)),
                ("wire", make_binary(env, &wire)),
                ("next_request_id", make_int(env, next as i64)),
                ("expect", expect),
                ("payload_len", make_int(env, payload_len as i64)),
            ],
        ),
    )
}

/// `encode_frame(flags, message_type, request_id, payload)`: one frame of
/// any type, COBS-encoded with its CRC and terminator. The typed builders
/// in `encode_request` are what a host normally sends; this is for vendor
/// message types and for tests that need a frame no host would build
/// (a reply, a reserved flag, a wrong id).
pub unsafe fn encode_frame(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let flags = get_u8(env, argv[0])?;
    let message_type = MessageType(get_u8(env, argv[1])?);
    let request_id = get_u16(env, argv[2])?;
    let payload = get_binary(env, argv[3], MAX_CHUNK)?;
    let frame = Frame {
        flags,
        message_type,
        request_id,
        payload,
    };
    // version + flags + type + id (2) + ULEB length (≤ 3) + payload + CRC (2).
    let mut raw = vec![0u8; payload.len() + 16];
    let raw_len = match encode_raw_frame(&frame, &mut raw) {
        Ok(len) => len,
        Err(e) => return Ok(error(env, protocol_error_term(env, e))),
    };
    let mut wire = vec![0u8; MAX_WIRE_BYTES];
    match encode_wire_frame(&raw[..raw_len], &mut wire) {
        Ok(len) => Ok(ok(env, make_binary(env, &wire[..len]))),
        Err(e) => Ok(error(env, protocol_error_term(env, e))),
    }
}
