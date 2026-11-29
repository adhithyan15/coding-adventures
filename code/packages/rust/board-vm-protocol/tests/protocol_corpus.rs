use board_vm_protocol::{
    crc16_ccitt_false, decode_capability_descriptor, decode_caps_report_header,
    decode_error_payload, decode_frame, decode_hello, decode_hello_ack, decode_ping, decode_pong,
    decode_program_begin, decode_program_chunk, decode_program_end, decode_run_report_header,
    decode_run_request, decode_store_program, decode_stream_frame, decode_value,
    encode_capability_descriptor, encode_caps_report, encode_error_payload, encode_frame,
    encode_hello, encode_hello_ack, encode_ping, encode_pong, encode_program_begin,
    encode_program_chunk, encode_program_end, encode_run_report_header, encode_run_request,
    encode_store_program, encode_stream_frame, encode_value, Frame, Hello, MessageType, Ping,
    ProtocolError,
};
use std::collections::HashSet;
use std::vec;
use std::vec::Vec;

const CORPUS: &str = include_str!("../../../../fixtures/board-vm/protocol/v1/frames.tsv");

struct Case<'a> {
    id: &'a str,
    operation: &'a str,
    input_hex: &'a str,
    expected: &'a str,
}

fn parse_cases() -> Vec<Case<'static>> {
    let mut lines = CORPUS.lines();
    assert_eq!(lines.next(), Some("# bvm-protocol-corpus-v1"));
    assert_eq!(lines.next(), Some("id\toperation\tinput_hex\texpected"));

    let mut ids = HashSet::new();
    let mut cases = Vec::new();
    for (line_index, line) in lines.enumerate() {
        assert!(
            !line.is_empty(),
            "unexpected blank row at line {}",
            line_index + 3
        );
        assert!(
            !line.starts_with('#'),
            "comments are only allowed in the header"
        );
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 4, "row has wrong field count: {line}");
        let [id, operation, input_hex, expected] = fields.as_slice() else {
            unreachable!("field count checked above")
        };
        assert!(
            !id.is_empty()
                && id.as_bytes()[0].is_ascii_uppercase()
                && id.bytes().all(|byte| byte.is_ascii_uppercase()
                    || byte.is_ascii_digit()
                    || byte == b'_'
                    || byte == b'-'),
            "invalid stable identifier: {id}"
        );
        assert!(ids.insert(*id), "duplicate stable identifier: {id}");
        assert!(matches!(
            *operation,
            "crc16"
                | "raw"
                | "frame"
                | "hello"
                | "hello_ack"
                | "capability"
                | "caps_header"
                | "program_begin"
                | "program_chunk"
                | "program_end"
                | "run_request"
                | "run_report_header"
                | "store_program"
                | "error"
                | "ping"
                | "pong"
                | "value"
        ));
        assert!(!expected.is_empty());
        cases.push(Case {
            id,
            operation,
            input_hex,
            expected,
        });
    }
    assert!(!cases.is_empty(), "corpus contains no vectors");
    cases
}

fn decode_hex(encoded: &str) -> Vec<u8> {
    if encoded == "-" {
        return Vec::new();
    }
    assert_eq!(encoded.len() % 2, 0, "odd hex length: {encoded}");
    assert!(
        encoded
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "hex must use lowercase digits: {encoded}"
    );
    encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16).unwrap() as u8;
            let low = (pair[1] as char).to_digit(16).unwrap() as u8;
            (high << 4) | low
        })
        .collect()
}

fn parse_decimal(value: &str) -> u32 {
    assert!(!value.is_empty());
    assert!(value.bytes().all(|byte| byte.is_ascii_digit()));
    assert!(
        value == "0" || !value.starts_with('0'),
        "noncanonical integer: {value}"
    );
    value.parse().expect("u32 decimal field")
}

fn parse_expected<'a>(case: &'a Case<'_>, operation: &str, expected_fields: usize) -> Vec<&'a str> {
    let prefix = format!("{operation}=");
    let expected = case
        .expected
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("{}: expected {prefix}..., got {}", case.id, case.expected));
    let fields: Vec<_> = expected.split(';').next().unwrap().split(',').collect();
    assert_eq!(
        fields.len(),
        expected_fields,
        "{}: malformed expectation",
        case.id
    );
    fields
}

fn protocol_error_category(error: ProtocolError) -> String {
    match error {
        ProtocolError::OutputTooSmall => "output_too_small".into(),
        ProtocolError::InputTooShort => "input_too_short".into(),
        ProtocolError::MissingTerminator => "missing_terminator".into(),
        ProtocolError::InvalidCobs => "invalid_cobs".into(),
        ProtocolError::TruncatedUleb => "truncated_uleb".into(),
        ProtocolError::UlebOverflow => "uleb_overflow".into(),
        ProtocolError::PayloadTooLarge => "payload_too_large".into(),
        ProtocolError::PayloadLengthMismatch => "payload_length_mismatch".into(),
        ProtocolError::BadCrc => "bad_crc".into(),
        ProtocolError::UnsupportedVersion(version) => format!("unsupported_version:{version}"),
        ProtocolError::ReservedFlags(flags) => format!("reserved_flags:{flags}"),
        ProtocolError::UnsupportedValue(value) => format!("unsupported_value:{value}"),
        ProtocolError::InvalidBool(value) => format!("invalid_bool:{value}"),
        ProtocolError::InvalidUtf8 => "invalid_utf8".into(),
        ProtocolError::TrailingBytes => "trailing_bytes".into(),
    }
}

fn check_error(actual: Result<(), ProtocolError>, case: &Case<'_>) {
    let expected = case
        .expected
        .strip_prefix("error=")
        .unwrap_or_else(|| panic!("{}: expected error, got {}", case.id, case.expected));
    match actual {
        Ok(()) => panic!("{}: expected error={expected}, got success", case.id),
        Err(error) => assert_eq!(
            protocol_error_category(error),
            expected,
            "{}: exact protocol error category",
            case.id
        ),
    }
}

fn check_payload_bytes(case: &Case<'_>, encoded: &[u8], input: &[u8]) {
    assert_eq!(
        case.expected, "round_trip",
        "{}: accepted payload expectation",
        case.id
    );
    assert_eq!(encoded, input, "{}: independent payload bytes", case.id);
}

macro_rules! payload_round_trip {
    ($case:expr, $input:expr, $decode:path, $encode:ident) => {{
        let value = match $decode($input) {
            Ok(value) => value,
            Err(error) => {
                check_error(Err(error), $case);
                continue;
            }
        };
        let mut encoded = vec![0; $input.len() + 16];
        let length = $encode(&value, &mut encoded)
            .unwrap_or_else(|error| panic!("{}: payload encode: {error:?}", $case.id));
        check_payload_bytes($case, &encoded[..length], $input);
    }};
}

fn check_frame_round_trip(case: &Case<'_>, fields: &[&str], payload: &[u8]) {
    assert_eq!(fields.len(), 5, "{}: frame field count", case.id);
    assert_eq!(fields[0], "v1", "{}: protocol version", case.id);
    let flags = parse_decimal(fields[1]) as u8;
    let message_type = parse_decimal(fields[2]) as u8;
    let request_id = parse_decimal(fields[3]) as u16;
    assert_eq!(decode_hex(fields[4]), payload, "{}: payload bytes", case.id);

    let input = decode_hex(case.input_hex);
    let mut raw = vec![0; payload.len() + 16];
    let mut wire = vec![0; payload.len() + payload.len() / 254 + 32];
    let frame = Frame {
        flags,
        message_type: MessageType(message_type),
        request_id,
        payload,
    };
    let wire_len = encode_stream_frame(&frame, &mut raw, &mut wire).unwrap_or_else(|error| {
        panic!("{}: independent frame encoding failed: {error:?}", case.id)
    });
    assert_eq!(&wire[..wire_len], input, "{}: oracle wire bytes", case.id);

    let mut decoded_raw = vec![0; payload.len() + 16];
    let decoded = decode_stream_frame(&input, &mut decoded_raw)
        .unwrap_or_else(|error| panic!("{}: expected valid frame, got {error:?}", case.id));
    assert_eq!(decoded.flags, flags, "{}: flags", case.id);
    assert_eq!(
        decoded.message_type.0, message_type,
        "{}: message tag",
        case.id
    );
    assert_eq!(decoded.request_id, request_id, "{}: request id", case.id);
    assert_eq!(decoded.payload, payload, "{}: payload", case.id);
}

#[test]
fn consumes_language_neutral_protocol_vectors() {
    let cases = parse_cases();
    let mut seen = HashSet::new();

    for case in &cases {
        seen.insert(case.id);
        let input = decode_hex(case.input_hex);
        if case.operation == "crc16" {
            let expected = case
                .expected
                .strip_prefix("crc16=")
                .unwrap_or_else(|| panic!("{}: expected CRC value", case.id));
            assert_eq!(expected.len(), 4);
            assert!(expected
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
            let actual = crc16_ccitt_false(&input);
            assert_eq!(
                format!("{actual:04x}"),
                expected,
                "{}: CRC check vector",
                case.id
            );
            continue;
        }

        let mut raw = vec![0; input.len() + 16];
        match case.operation {
            "hello_ack" => payload_round_trip!(case, &input, decode_hello_ack, encode_hello_ack),
            "capability" => payload_round_trip!(
                case,
                &input,
                decode_capability_descriptor,
                encode_capability_descriptor
            ),
            "program_begin" => {
                payload_round_trip!(case, &input, decode_program_begin, encode_program_begin)
            }
            "program_chunk" => {
                payload_round_trip!(case, &input, decode_program_chunk, encode_program_chunk)
            }
            "program_end" => {
                payload_round_trip!(case, &input, decode_program_end, encode_program_end)
            }
            "run_request" => {
                payload_round_trip!(case, &input, decode_run_request, encode_run_request)
            }
            "store_program" => {
                payload_round_trip!(case, &input, decode_store_program, encode_store_program)
            }
            "error" => {
                payload_round_trip!(case, &input, decode_error_payload, encode_error_payload)
            }
            "pong" => payload_round_trip!(case, &input, decode_pong, encode_pong),
            "value" => payload_round_trip!(case, &input, decode_value, encode_value),
            "caps_header" => {
                let (header, remaining) = match decode_caps_report_header(&input) {
                    Ok(decoded) => decoded,
                    Err(error) => {
                        check_error(Err(error), case);
                        continue;
                    }
                };
                assert_eq!(
                    remaining.remaining_len(),
                    0,
                    "{}: capabilities remaining",
                    case.id
                );
                let mut encoded = vec![0; input.len() + 16];
                let length = encode_caps_report(&header, &[], &mut encoded)
                    .unwrap_or_else(|error| panic!("{}: CAPS report encode: {error:?}", case.id));
                check_payload_bytes(case, &encoded[..length], &input);
            }
            "run_report_header" => {
                let (header, remaining) = match decode_run_report_header(&input) {
                    Ok(decoded) => decoded,
                    Err(error) => {
                        check_error(Err(error), case);
                        continue;
                    }
                };
                assert_eq!(
                    remaining.remaining_len(),
                    0,
                    "{}: returns remaining",
                    case.id
                );
                let mut encoded = vec![0; input.len() + 16];
                let length = encode_run_report_header(&header, &mut encoded)
                    .unwrap_or_else(|error| panic!("{}: RUN report encode: {error:?}", case.id));
                check_payload_bytes(case, &encoded[..length], &input);
            }
            "raw" => match decode_frame(&input) {
                Ok(frame) => {
                    let fields = parse_expected(case, "raw", 5);
                    assert_eq!(fields[0], "v1", "{}: protocol version", case.id);
                    let flags = parse_decimal(fields[1]) as u8;
                    let message_type = parse_decimal(fields[2]) as u8;
                    let request_id = parse_decimal(fields[3]) as u16;
                    let payload = decode_hex(fields[4]);
                    assert_eq!(frame.flags, flags, "{}: flags", case.id);
                    assert_eq!(
                        frame.message_type.0, message_type,
                        "{}: message type",
                        case.id
                    );
                    assert_eq!(frame.request_id, request_id, "{}: request id", case.id);
                    assert_eq!(frame.payload, payload, "{}: payload", case.id);

                    let expected_frame = Frame {
                        flags,
                        message_type: MessageType(message_type),
                        request_id,
                        payload: &payload,
                    };
                    let mut encoded = vec![0; payload.len() + 16];
                    let encoded_len = encode_frame(&expected_frame, &mut encoded)
                        .unwrap_or_else(|error| panic!("{}: raw frame encode: {error:?}", case.id));
                    let canonical = case
                        .expected
                        .split_once(";canonical=")
                        .map(|(_, hex)| decode_hex(hex))
                        .unwrap_or_else(|| input.clone());
                    assert_eq!(
                        &encoded[..encoded_len],
                        canonical,
                        "{}: oracle raw bytes",
                        case.id
                    );
                }
                Err(error) => check_error(Err(error), case),
            },
            "frame" => match decode_stream_frame(&input, &mut raw) {
                Ok(frame) => {
                    let fields = parse_expected(case, "frame", 5);
                    let payload = decode_hex(fields[4]);
                    check_frame_round_trip(case, &fields, &payload);
                    assert_eq!(frame.payload, payload, "{}: decoded payload", case.id);
                }
                Err(error) => check_error(Err(error), case),
            },
            "hello" => {
                let frame = decode_stream_frame(&input, &mut raw);
                match frame {
                    Ok(frame) => match decode_hello(frame.payload) {
                        Ok(hello) => {
                            let fields = parse_expected(case, "hello", 9);
                            assert_eq!(fields[0], "v1", "{}: protocol version", case.id);
                            let flags = parse_decimal(fields[1]) as u8;
                            let message_type = parse_decimal(fields[2]) as u8;
                            let request_id = parse_decimal(fields[3]) as u16;
                            let payload = decode_hex(fields[4]);
                            let min_version = parse_decimal(fields[5]) as u8;
                            let max_version = parse_decimal(fields[6]) as u8;
                            let host_name_bytes = decode_hex(fields[7]);
                            let host_name =
                                core::str::from_utf8(&host_name_bytes).expect("expected UTF-8");
                            let nonce = parse_decimal(fields[8]);
                            assert_eq!(frame.flags, flags, "{}: flags", case.id);
                            assert_eq!(
                                frame.message_type.0, message_type,
                                "{}: message type",
                                case.id
                            );
                            assert_eq!(frame.request_id, request_id, "{}: request id", case.id);
                            assert_eq!(frame.payload, payload, "{}: payload bytes", case.id);
                            assert_eq!(hello.min_version, min_version, "{}: min version", case.id);
                            assert_eq!(hello.max_version, max_version, "{}: max version", case.id);
                            assert_eq!(
                                hello.host_name.as_bytes(),
                                host_name_bytes,
                                "{}: host name",
                                case.id
                            );
                            assert_eq!(hello.host_nonce, nonce, "{}: nonce", case.id);

                            let expected_hello = Hello {
                                min_version,
                                max_version,
                                host_name,
                                host_nonce: nonce,
                            };
                            let mut encoded_payload = [0; 64];
                            let payload_len = encode_hello(&expected_hello, &mut encoded_payload)
                                .unwrap_or_else(|error| {
                                    panic!("{}: HELLO encode: {error:?}", case.id)
                                });
                            assert_eq!(
                                &encoded_payload[..payload_len],
                                payload,
                                "{}: typed HELLO bytes",
                                case.id
                            );
                            check_frame_round_trip(
                                case,
                                &["v1", fields[1], fields[2], fields[3], fields[4]],
                                &encoded_payload[..payload_len],
                            );
                        }
                        Err(error) => check_error(Err(error), case),
                    },
                    Err(error) => check_error(Err(error), case),
                }
            }
            "ping" => {
                let frame = decode_stream_frame(&input, &mut raw);
                match frame {
                    Ok(frame) => match decode_ping(frame.payload) {
                        Ok(ping) => {
                            let fields = parse_expected(case, "ping", 6);
                            assert_eq!(fields[0], "v1", "{}: protocol version", case.id);
                            let flags = parse_decimal(fields[1]) as u8;
                            let message_type = parse_decimal(fields[2]) as u8;
                            let request_id = parse_decimal(fields[3]) as u16;
                            let payload = decode_hex(fields[4]);
                            let nonce = parse_decimal(fields[5]);
                            assert_eq!(frame.flags, flags, "{}: flags", case.id);
                            assert_eq!(
                                frame.message_type.0, message_type,
                                "{}: message type",
                                case.id
                            );
                            assert_eq!(frame.request_id, request_id, "{}: request id", case.id);
                            assert_eq!(frame.payload, payload, "{}: payload bytes", case.id);
                            assert_eq!(ping.nonce, nonce, "{}: nonce", case.id);

                            let expected_ping = Ping { nonce };
                            let mut encoded_payload = [0; 4];
                            let payload_len = encode_ping(&expected_ping, &mut encoded_payload)
                                .unwrap_or_else(|error| {
                                    panic!("{}: PING encode: {error:?}", case.id)
                                });
                            assert_eq!(
                                &encoded_payload[..payload_len],
                                payload,
                                "{}: typed PING bytes",
                                case.id
                            );
                            check_frame_round_trip(
                                case,
                                &["v1", fields[1], fields[2], fields[3], fields[4]],
                                &encoded_payload[..payload_len],
                            );
                        }
                        Err(error) => check_error(Err(error), case),
                    },
                    Err(error) => check_error(Err(error), case),
                }
            }
            operation => panic!("{}: unsupported test operation {operation}", case.id),
        }
    }

    for required in [
        "CRC16_CHECK_123456789",
        "HELLO_RAW",
        "PING_RAW",
        "HELLO_V1",
        "HELLO_UTF8_NAME",
        "PING_V1",
        "VENDOR_MESSAGE_TYPE_80",
        "FRAME_PAYLOAD_LENGTH_0",
        "FRAME_PAYLOAD_LENGTH_127",
        "FRAME_PAYLOAD_LENGTH_128",
        "FRAME_PAYLOAD_LENGTH_16383",
        "FRAME_PAYLOAD_LENGTH_16384",
        "BAD_CRC",
        "UNSUPPORTED_VERSION_2",
        "RESERVED_FLAGS_08",
        "ULEB_TRUNCATED",
        "ULEB_OVERFLOW",
        "ULEB_NONMINIMAL_ZERO_COMPAT",
        "PAYLOAD_LENGTH_MISMATCH",
        "HELLO_INVALID_UTF8",
        "HELLO_TRUNCATED_PAYLOAD",
        "HELLO_ACK_V1",
        "CAPABILITY_V1",
        "CAPS_HEADER_V1",
        "PROGRAM_BEGIN_V1",
        "PROGRAM_CHUNK_V1",
        "PROGRAM_END_V1",
        "RUN_REQUEST_V1",
        "RUN_REPORT_HEADER_V1",
        "STORE_PROGRAM_V1",
        "ERROR_PAYLOAD_V1",
        "PING_TRUNCATED_PAYLOAD",
        "PING_TRAILING_PAYLOAD_BYTE",
        "PONG_V1",
        "VALUE_UNIT",
        "VALUE_BOOL_FALSE",
        "VALUE_BOOL_TRUE",
        "VALUE_U8",
        "VALUE_U16",
        "VALUE_U32",
        "VALUE_I16",
        "VALUE_HANDLE",
        "VALUE_BYTES",
        "VALUE_STRING",
        "VALUE_UNSUPPORTED_TAG",
        "VALUE_INVALID_BOOL",
        "HELLO_ACK_TRUNCATED",
        "HELLO_ACK_INVALID_UTF8",
        "HELLO_ACK_TRAILING",
        "CAPABILITY_TRUNCATED",
        "CAPABILITY_INVALID_UTF8",
        "CAPABILITY_TRAILING",
        "CAPS_HEADER_TRUNCATED",
        "CAPS_HEADER_INVALID_BOOL",
        "CAPS_HEADER_INVALID_UTF8",
        "PROGRAM_BEGIN_TRUNCATED",
        "PROGRAM_BEGIN_UNSUPPORTED_FORMAT",
        "PROGRAM_BEGIN_TRAILING",
        "PROGRAM_CHUNK_TRUNCATED",
        "PROGRAM_CHUNK_TRUNCATED_LENGTH",
        "PROGRAM_CHUNK_TRAILING",
        "PROGRAM_END_TRUNCATED",
        "PROGRAM_END_TRAILING",
        "RUN_REQUEST_TRUNCATED",
        "RUN_REQUEST_RESERVED_FLAGS",
        "RUN_REQUEST_TRAILING",
        "RUN_REPORT_HEADER_TRUNCATED",
        "RUN_REPORT_HEADER_UNSUPPORTED_STATUS",
        "STORE_PROGRAM_TRUNCATED",
        "STORE_PROGRAM_INVALID_POLICY",
        "STORE_PROGRAM_TRAILING",
        "ERROR_PAYLOAD_TRUNCATED",
        "ERROR_PAYLOAD_INVALID_UTF8",
        "ERROR_PAYLOAD_TRAILING",
        "PONG_TRUNCATED",
        "PONG_TRAILING",
        "VALUE_TRUNCATED",
        "VALUE_TRUNCATED_BYTES",
        "VALUE_INVALID_UTF8",
        "VALUE_TRAILING",
    ] {
        assert!(
            seen.contains(required),
            "required stable vector disappeared: {required}"
        );
    }
}
