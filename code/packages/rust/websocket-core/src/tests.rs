use super::*;

const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn request_with(lines: &[&str]) -> Vec<u8> {
    let mut request = String::from("GET /chat HTTP/1.1\r\n");
    for line in lines {
        request.push_str(line);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    request.into_bytes()
}

fn valid_request() -> Vec<u8> {
    request_with(&[
        "Host: server.example.com",
        "Upgrade: websocket",
        "Connection: keep-alive, Upgrade",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
        "Sec-WebSocket-Version: 13",
    ])
}

fn valid_response(accept: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )
    .into_bytes()
}

#[test]
fn rfc_accept_example_and_server_handshake_preserve_coalesced_bytes() {
    assert_eq!(derive_accept(RFC_KEY), RFC_ACCEPT);
    let mut input = valid_request();
    let consumed = input.len();
    input.extend_from_slice(&[0x81, 0x01, b'\n']);
    let handshake = accept_server_request(&input).expect("valid server handshake");
    assert_eq!(handshake.consumed(), consumed);
    assert_eq!(&input[handshake.consumed()..], [0x81, 0x01, b'\n']);
    assert_eq!(handshake.response(), valid_response(RFC_ACCEPT));
}

#[test]
fn client_request_and_response_round_trip() {
    let nonce = *b"the sample nonce";
    let client = build_client_request("server.example.com", "/chat?room=1", nonce)
        .expect("valid client request");
    let request = core::str::from_utf8(client.bytes()).expect("ASCII request");
    assert!(request.starts_with("GET /chat?room=1 HTTP/1.1\r\n"));
    assert!(request.contains(&format!("Sec-WebSocket-Key: {RFC_KEY}\r\n")));
    assert_eq!(client.expected_accept(), RFC_ACCEPT);

    let mut response = valid_response(client.expected_accept());
    let consumed = response.len();
    response.extend_from_slice(&[0x81, 0x00]);
    assert_eq!(
        validate_client_response(&response, client.expected_accept()).expect("valid response"),
        consumed
    );
}

#[test]
fn handshake_is_incremental_strict_crlf_and_bounded() {
    assert_eq!(
        accept_server_request(b"GET / HTTP/1.1\r\n"),
        Err(WebSocketError::IncompleteHandshake)
    );
    assert_eq!(
        accept_server_request(b"GET / HTTP/1.1\n\n"),
        Err(WebSocketError::InvalidHandshake)
    );
    assert_eq!(
        accept_server_request(b"GET / HTTP/1.1\rX"),
        Err(WebSocketError::InvalidHandshake)
    );
    assert_eq!(
        accept_server_request(&vec![b'a'; MAX_HANDSHAKE_BYTES]),
        Err(WebSocketError::HandshakeTooLarge)
    );
    let mut oversized = vec![b'a'; MAX_HANDSHAKE_BYTES + 1];
    oversized.extend_from_slice(b"\r\n\r\n");
    assert_eq!(
        accept_server_request(&oversized),
        Err(WebSocketError::HandshakeTooLarge)
    );
}

#[test]
fn client_builder_rejects_field_injection_and_oversize() {
    for (host, target) in [
        ("", "/"),
        ("example.com\r\nX: y", "/"),
        ("example.com", "relative"),
        ("example.com", "/bad path"),
        ("example.com", "/path#fragment"),
        ("éxample.com", "/"),
    ] {
        assert_eq!(
            build_client_request(host, target, [0; 16]),
            Err(WebSocketError::HeaderInjection)
        );
    }
    let huge_target = format!("/{}", "a".repeat(MAX_HANDSHAKE_BYTES));
    assert_eq!(
        build_client_request("example.com", &huge_target, [0; 16]),
        Err(WebSocketError::HandshakeTooLarge)
    );
}

#[test]
fn server_rejects_missing_conflicting_and_unsupported_upgrade_fields() {
    let cases = vec![
        b"POST /chat HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n".to_vec(),
        b"GET /chat HTTP/1.0\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n".to_vec(),
        request_with(&["Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Host: y", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Upgrade: h2c", "Connection: keep-alive", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 12"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13", "Sec-WebSocket-Version: 13"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13", "Sec-WebSocket-Extensions: permessage-deflate"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13", "Sec-WebSocket-Protocol: chat"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13", "Content-Length: 0"]),
        request_with(&["Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13", "Transfer-Encoding: chunked"]),
        request_with(&["Host: x\u{7f}", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==", "Sec-WebSocket-Version: 13"]),
    ];
    for request in cases {
        assert!(
            accept_server_request(&request).is_err(),
            "request must fail"
        );
    }
}

#[test]
fn server_requires_one_canonical_sixteen_byte_key() {
    for key in [
        "not-base64",
        "YQ==",
        "dGhlIHNhbXBsZSBub25jZQ=",
        "dGhlIHNhbXBsZSBub25jZR==",
        "dGhlIHNhbXBsZSBub25jZQ!!",
    ] {
        let request = request_with(&[
            "Host: x",
            "Upgrade: websocket",
            "Connection: Upgrade",
            &format!("Sec-WebSocket-Key: {key}"),
            "Sec-WebSocket-Version: 13",
        ]);
        assert!(matches!(
            accept_server_request(&request),
            Err(WebSocketError::InvalidBase64)
        ));
    }
    let duplicate = request_with(&[
        "Host: x",
        "Upgrade: websocket",
        "Connection: Upgrade",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
        "Sec-WebSocket-Version: 13",
    ]);
    assert_eq!(
        accept_server_request(&duplicate),
        Err(WebSocketError::InvalidHandshake)
    );
    assert_eq!(decode_base64("+///").unwrap(), [0xfb, 0xff, 0xff]);
    assert_eq!(
        decode_base64("YQ==YQ=="),
        Err(WebSocketError::InvalidBase64)
    );
}

#[test]
fn client_rejects_invalid_upgrade_responses() {
    let cases = [
        "HTTP/1.0 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n",
        "HTTP/1.1 200 OK\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: close\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: wrong\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Extensions: x\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Protocol: chat\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nTransfer-Encoding: chunked\r\n\r\n",
    ];
    for response in cases {
        assert_eq!(
            validate_client_response(response.as_bytes(), RFC_ACCEPT),
            Err(WebSocketError::InvalidHandshake)
        );
    }
    assert_eq!(
        validate_client_response(b"HTTP/1.1 101 Switching Protocols\r\n", RFC_ACCEPT),
        Err(WebSocketError::IncompleteHandshake)
    );
}

fn round_trip(role: EndpointRole, frame: &Frame, key: Option<[u8; 4]>) -> Frame {
    let wire = encode_frame(role, frame, key).expect("encode frame");
    let peer = match role {
        EndpointRole::Client => EndpointRole::Server,
        EndpointRole::Server => EndpointRole::Client,
    };
    let mut decoder = FrameDecoder::new(peer, frame.payload.len().max(1));
    decoder.push(&wire).expect("decode frame").remove(0)
}

#[test]
fn frame_round_trips_small_extended_and_large_lengths() {
    for length in [0, 1, 125, 126, 65_535, 65_536] {
        let frame = Frame::binary(vec![0x5a; length]);
        assert_eq!(round_trip(EndpointRole::Server, &frame, None), frame);
        assert_eq!(
            round_trip(EndpointRole::Client, &frame, Some([1, 2, 3, 4])),
            frame
        );
    }
}

#[test]
fn rfc_masked_hello_example_decodes_exactly() {
    let wire = [
        0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
    ];
    let frames = FrameDecoder::new(EndpointRole::Server, 5)
        .push(&wire)
        .expect("decode RFC masked frame");
    assert_eq!(frames, [Frame::text("Hello")]);
    assert_eq!(
        encode_frame(EndpointRole::Server, &Frame::text("Hello"), None).unwrap(),
        b"\x81\x05Hello"
    );
}

#[test]
fn decoder_accepts_bytewise_input_and_multiple_frames() {
    let first = Frame::text("hello");
    let second = Frame::binary([1, 2, 3]);
    let mut wire = encode_frame(EndpointRole::Server, &first, None).unwrap();
    wire.extend_from_slice(&encode_frame(EndpointRole::Server, &second, None).unwrap());
    let mut decoder = FrameDecoder::new(EndpointRole::Client, 100);
    let mut decoded = Vec::new();
    for byte in &wire {
        decoded.extend(decoder.push(core::slice::from_ref(byte)).unwrap());
    }
    assert_eq!(decoded, [first, second]);
    assert_eq!(decoder.buffered_len(), 0);

    let partial = encode_frame(EndpointRole::Server, &Frame::text("partial"), None).unwrap();
    assert!(decoder.push(&partial[..3]).unwrap().is_empty());
    assert_eq!(decoder.buffered_len(), 3);
    assert_eq!(decoder.push(&partial[3..]).unwrap().len(), 1);

    let mut masked_extended = FrameDecoder::new(EndpointRole::Server, 126);
    assert!(masked_extended.push(&[0x82, 0xfe, 0]).unwrap().is_empty());
    assert_eq!(masked_extended.buffered_len(), 3);
}

#[test]
fn every_control_and_fragment_opcode_round_trips_on_wire() {
    let frames = [
        Frame::new(false, Opcode::Continuation, [1]).unwrap(),
        Frame::ping([2]).unwrap(),
        Frame::pong([3]).unwrap(),
        Frame::close(Some(1000), "done").unwrap(),
    ];
    for frame in frames {
        assert_eq!(round_trip(EndpointRole::Server, &frame, None), frame);
        assert_eq!(
            round_trip(EndpointRole::Client, &frame, Some([4, 3, 2, 1])),
            frame
        );
    }
}

#[test]
fn encoder_and_decoder_enforce_mask_direction() {
    let frame = Frame::text("hello");
    assert_eq!(
        encode_frame(EndpointRole::Client, &frame, None),
        Err(WebSocketError::MaskDirection)
    );
    assert_eq!(
        encode_frame(EndpointRole::Server, &frame, Some([0; 4])),
        Err(WebSocketError::MaskDirection)
    );
    let server_wire = encode_frame(EndpointRole::Server, &frame, None).unwrap();
    assert_eq!(
        FrameDecoder::new(EndpointRole::Server, 10).push(&server_wire),
        Err(WebSocketError::MaskDirection)
    );
    let client_wire = encode_frame(EndpointRole::Client, &frame, Some([9; 4])).unwrap();
    assert_eq!(
        FrameDecoder::new(EndpointRole::Client, 10).push(&client_wire),
        Err(WebSocketError::MaskDirection)
    );
}

#[test]
fn decoder_rejects_reserved_opcode_and_noncanonical_lengths() {
    let cases = [
        (vec![0xc1, 0], WebSocketError::ReservedBits),
        (vec![0x83, 0], WebSocketError::InvalidOpcode),
        (vec![0x82, 126, 0, 125], WebSocketError::NonCanonicalLength),
        (
            vec![0x82, 127, 0, 0, 0, 0, 0, 0, 0xff, 0xff],
            WebSocketError::NonCanonicalLength,
        ),
        (
            vec![0x82, 127, 0x80, 0, 0, 0, 0, 1, 0, 0],
            WebSocketError::NonCanonicalLength,
        ),
        (vec![0x09, 0], WebSocketError::InvalidControlFrame),
        (vec![0x89, 126, 0, 126], WebSocketError::InvalidControlFrame),
    ];
    for (wire, expected) in cases {
        assert_eq!(
            FrameDecoder::new(EndpointRole::Client, usize::MAX).push(&wire),
            Err(expected)
        );
    }
}

#[test]
fn decoder_rejects_declared_oversize_before_payload_arrives() {
    let mut decoder = FrameDecoder::new(EndpointRole::Client, 4);
    assert_eq!(decoder.push(&[0x82, 5]), Err(WebSocketError::FrameTooLarge));
    let mut decoder = FrameDecoder::new(EndpointRole::Client, 125);
    assert_eq!(
        decoder.push(&[0x82, 126, 0, 126]),
        Err(WebSocketError::FrameTooLarge)
    );
}

#[test]
fn frame_constructors_validate_controls_and_close_payloads() {
    assert_eq!(
        Frame::new(false, Opcode::Ping, []),
        Err(WebSocketError::InvalidControlFrame)
    );
    assert_eq!(
        Frame::ping(vec![0; 126]),
        Err(WebSocketError::InvalidControlFrame)
    );
    assert_eq!(
        Frame::new(true, Opcode::Close, [1]),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert_eq!(
        Frame::close(Some(1005), "reserved"),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert_eq!(
        Frame::new(true, Opcode::Close, 1005_u16.to_be_bytes()),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert_eq!(
        Frame::close(None, "reason without code"),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert_eq!(
        Frame::close(Some(1000), &"x".repeat(124)),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert_eq!(
        Frame::new(true, Opcode::Close, [0x03, 0xe8, 0xff]),
        Err(WebSocketError::InvalidCloseFrame)
    );
    assert!(Frame::pong([1, 2]).is_ok());
    assert_eq!(Frame::close(None, "").unwrap().payload(), []);
    assert_eq!(
        complete_data_event(Opcode::Ping, Vec::new()),
        Err(WebSocketError::InvalidFragmentation)
    );
}

#[test]
fn fragmentation_reassembles_split_utf8_with_interleaved_ping() {
    let source = "héllo".as_bytes();
    let fragments = fragment_message(Opcode::Text, source, 2).expect("fragment text");
    assert_eq!(fragments.len(), 3);
    assert_eq!(fragments[0].opcode(), Opcode::Text);
    assert!(!fragments[0].is_final());
    assert_eq!(fragments[2].opcode(), Opcode::Continuation);
    assert!(fragments[2].is_final());

    let mut assembler = MessageAssembler::new(100);
    assert_eq!(assembler.push(fragments[0].clone()).unwrap(), None);
    assert!(assembler.is_fragmented());
    let ping = assembler
        .push(Frame::ping(b"still here".to_vec()).unwrap())
        .unwrap()
        .expect("ping event");
    assert_eq!(ping, MessageEvent::Ping(b"still here".to_vec()));
    let pong = control_reply(&ping).expect("automatic pong");
    assert_eq!(pong.opcode(), Opcode::Pong);
    assert_eq!(pong.payload(), b"still here");
    assert!(assembler.push(fragments[1].clone()).unwrap().is_none());
    assert_eq!(
        assembler.push(fragments[2].clone()).unwrap(),
        Some(MessageEvent::Text("héllo".to_string()))
    );
    assert!(!assembler.is_fragmented());
}

#[test]
fn one_mebibyte_binary_message_fragments_and_reassembles() {
    let payload = (0..1024 * 1024)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let fragments = fragment_message(Opcode::Binary, &payload, 64 * 1024).unwrap();
    assert_eq!(fragments.len(), 16);
    let mut assembler = MessageAssembler::new(payload.len());
    let mut event = None;
    for fragment in fragments {
        event = assembler.push(fragment).unwrap().or(event);
    }
    assert_eq!(event, Some(MessageEvent::Binary(payload)));
}

#[test]
fn assembler_emits_binary_and_pong_events() {
    let mut assembler = MessageAssembler::new(10);
    assert_eq!(
        assembler.push(Frame::binary([1, 2, 3])).unwrap(),
        Some(MessageEvent::Binary(vec![1, 2, 3]))
    );
    assert_eq!(
        assembler.push(Frame::pong([4, 5]).unwrap()).unwrap(),
        Some(MessageEvent::Pong(vec![4, 5]))
    );
    assert!(control_reply(&MessageEvent::Binary(vec![])).is_none());
    assert!(control_reply(&MessageEvent::Pong(vec![])).is_none());
    assert!(control_reply(&MessageEvent::Text(String::new())).is_none());
}

#[test]
fn assembler_rejects_fragmentation_utf8_and_size_failures() {
    let mut assembler = MessageAssembler::new(3);
    assert_eq!(
        assembler.push(Frame::new(true, Opcode::Continuation, []).unwrap()),
        Err(WebSocketError::InvalidFragmentation)
    );
    assert_eq!(
        assembler.push(Frame::new(false, Opcode::Text, b"ab".to_vec()).unwrap()),
        Ok(None)
    );
    assert_eq!(
        assembler.push(Frame::binary([1])),
        Err(WebSocketError::InvalidFragmentation)
    );

    let mut oversized = MessageAssembler::new(3);
    oversized
        .push(Frame::new(false, Opcode::Binary, [1, 2]).unwrap())
        .unwrap();
    assert_eq!(
        oversized.push(Frame::new(true, Opcode::Continuation, [3, 4]).unwrap()),
        Err(WebSocketError::MessageTooLarge)
    );
    let mut complete_oversized = MessageAssembler::new(1);
    assert_eq!(
        complete_oversized.push(Frame::binary([1, 2])),
        Err(WebSocketError::MessageTooLarge)
    );
    let mut invalid_text = MessageAssembler::new(10);
    assert_eq!(
        invalid_text.push(Frame::new(true, Opcode::Text, [0xff]).unwrap()),
        Err(WebSocketError::InvalidUtf8)
    );
}

#[test]
fn fragment_helper_validates_inputs_and_empty_messages() {
    assert_eq!(
        fragment_message(Opcode::Ping, b"x", 1),
        Err(WebSocketError::InvalidFragmentation)
    );
    assert_eq!(
        fragment_message(Opcode::Binary, b"x", 0),
        Err(WebSocketError::InvalidFragmentation)
    );
    assert_eq!(
        fragment_message(Opcode::Text, &[0xff], 1),
        Err(WebSocketError::InvalidUtf8)
    );
    let empty = fragment_message(Opcode::Binary, b"", 8).unwrap();
    assert_eq!(empty, [Frame::binary([])]);
}

#[test]
fn close_event_exposes_validated_status_and_builds_echo() {
    let mut assembler = MessageAssembler::new(10);
    assembler
        .push(Frame::new(false, Opcode::Binary, [1, 2]).unwrap())
        .unwrap();
    assert!(assembler.is_fragmented());
    let event = assembler
        .push(Frame::close(Some(1000), "done").unwrap())
        .unwrap()
        .expect("close event");
    let MessageEvent::Close(close) = &event else {
        panic!("expected close event");
    };
    assert_eq!(close.code(), Some(1000));
    assert_eq!(close.reason(), "done");
    assert!(assembler.is_closed());
    assert!(!assembler.is_fragmented());
    assert_eq!(
        assembler.push(Frame::text("late")),
        Err(WebSocketError::ClosedSession)
    );
    assert_eq!(
        assembler.push(Frame::pong([]).unwrap()).unwrap(),
        Some(MessageEvent::Pong(Vec::new()))
    );
    let echo = control_reply(&event).expect("close echo");
    assert_eq!(echo, Frame::close(Some(1000), "done").unwrap());

    let empty_event = MessageEvent::Close(decode_close_payload(&[]).unwrap());
    let MessageEvent::Close(empty_close) = &empty_event else {
        unreachable!()
    };
    assert_eq!(empty_close.code(), None);
    assert_eq!(empty_close.reason(), "");
    assert_eq!(
        control_reply(&empty_event).unwrap(),
        Frame::close(None, "").unwrap()
    );
}

#[test]
fn valid_close_code_ranges_are_enforced() {
    for code in [1000, 1014, 3000, 4999] {
        assert!(Frame::close(Some(code), "").is_ok());
    }
    for code in [0, 999, 1004, 1005, 1006, 1015, 2000, 2999, 5000] {
        assert_eq!(
            Frame::close(Some(code), ""),
            Err(WebSocketError::InvalidCloseFrame)
        );
    }
}

#[test]
fn diagnostics_are_stable_and_payload_free() {
    let errors = [
        WebSocketError::IncompleteHandshake,
        WebSocketError::HandshakeTooLarge,
        WebSocketError::InvalidHandshake,
        WebSocketError::HeaderInjection,
        WebSocketError::InvalidBase64,
        WebSocketError::ReservedBits,
        WebSocketError::InvalidOpcode,
        WebSocketError::MaskDirection,
        WebSocketError::NonCanonicalLength,
        WebSocketError::FrameTooLarge,
        WebSocketError::InvalidControlFrame,
        WebSocketError::InvalidCloseFrame,
        WebSocketError::InvalidUtf8,
        WebSocketError::InvalidFragmentation,
        WebSocketError::MessageTooLarge,
        WebSocketError::ClosedSession,
    ];
    for error in errors {
        let rendered = error.to_string();
        assert!(rendered.starts_with("websocket:"));
        assert!(!rendered.contains(RFC_KEY));
        assert!(!rendered.contains("payload"));
    }
}
