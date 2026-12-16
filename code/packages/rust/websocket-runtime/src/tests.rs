use super::*;

fn info() -> WebSocketConnectionInfo {
    WebSocketConnectionInfo {
        id: ConnectionId(1),
        peer_addr: "127.0.0.1:1234".parse().unwrap(),
        local_addr: "127.0.0.1:4321".parse().unwrap(),
    }
}

fn state() -> ServerConnectionState<Vec<MessageEvent>> {
    ServerConnectionState {
        application: Vec::new(),
        phase: ServerPhase::Handshake(Vec::new()),
    }
}

fn request() -> Vec<u8> {
    build_client_request("localhost", "/chief", [7; 16])
        .unwrap()
        .bytes()
        .to_vec()
}

#[test]
fn fragmented_upgrade_then_coalesced_frame_is_processed() {
    let mut state = state();
    let request = request();
    let split = request.len() - 3;
    let first = server_input(
        info(),
        &mut state,
        &request[..split],
        1024,
        1024,
        &|_, _, _| WebSocketHandlerResult::default(),
    );
    assert!(first.write.is_empty());

    let frame = encode_frame(
        EndpointRole::Client,
        &Frame::text("hello"),
        Some([1, 2, 3, 4]),
    )
    .unwrap();
    let mut suffix = request[split..].to_vec();
    suffix.extend_from_slice(&frame);
    let second = server_input(
        info(),
        &mut state,
        &suffix,
        1024,
        1024,
        &|_, events, event| {
            events.push(event);
            WebSocketHandlerResult::send(Frame::text("echo"))
        },
    );
    assert!(second.write.starts_with(b"HTTP/1.1 101"));
    assert_eq!(state.application, vec![MessageEvent::Text("hello".into())]);
    assert!(second.write.ends_with(&[0x81, 4, b'e', b'c', b'h', b'o']));
}

#[test]
fn invalid_and_oversized_upgrades_are_bounded_and_closed() {
    for input in [
        b"GET / HTTP/1.0\r\n\r\n".as_slice(),
        &vec![b'x'; MAX_HANDSHAKE_BYTES + 1],
    ] {
        let mut state = state();
        let result = server_input(info(), &mut state, input, 1024, 1024, &|_, _, _| {
            WebSocketHandlerResult::default()
        });
        assert!(result.close);
        assert_eq!(result.write, BAD_REQUEST);
    }
}

#[test]
fn ping_and_close_receive_automatic_replies() {
    let mut state = state();
    let request = request();
    let accepted = server_input(info(), &mut state, &request, 1024, 1024, &|_, _, _| {
        WebSocketHandlerResult::default()
    });
    assert!(accepted.write.starts_with(b"HTTP/1.1 101"));

    let ping = encode_frame(
        EndpointRole::Client,
        &Frame::ping(b"ok".to_vec()).unwrap(),
        Some([1; 4]),
    )
    .unwrap();
    let pong = server_input(
        info(),
        &mut state,
        &ping,
        1024,
        1024,
        &|_, events, event| {
            events.push(event);
            WebSocketHandlerResult::default()
        },
    );
    assert_eq!(pong.write, vec![0x8a, 2, b'o', b'k']);

    let close = encode_frame(
        EndpointRole::Client,
        &Frame::close(Some(1000), "bye").unwrap(),
        Some([2; 4]),
    )
    .unwrap();
    let reply = server_input(
        info(),
        &mut state,
        &close,
        1024,
        1024,
        &|_, events, event| {
            events.push(event);
            WebSocketHandlerResult::send(Frame::text("must-not-follow-close"))
        },
    );
    assert!(reply.close);
    assert_eq!(reply.write[0], 0x88);
    assert_eq!(reply.write.len(), 7);
    let after_close = server_input(info(), &mut state, b"ignored", 1024, 1024, &|_, _, _| {
        WebSocketHandlerResult::default()
    });
    assert!(after_close.close);
    assert!(after_close.write.is_empty());
}

#[test]
fn protocol_error_codes_are_specific() {
    for (error, code) in [
        (WebSocketError::InvalidUtf8, 1007_u16),
        (WebSocketError::FrameTooLarge, 1009),
        (WebSocketError::InvalidOpcode, 1002),
    ] {
        let result = protocol_close(error);
        assert!(result.close);
        assert_eq!(&result.write[2..4], &code.to_be_bytes());
    }
}

#[test]
fn options_and_error_displays_are_payload_free() {
    let invalid_server = WebSocketServerOptions {
        max_frame_payload: 0,
        ..WebSocketServerOptions::default()
    };
    assert!(matches!(
        validate_server_options(&invalid_server),
        Err(WebSocketRuntimeError::InvalidOptions)
    ));
    let invalid_client = WebSocketClientOptions {
        read_chunk_size: 0,
        ..WebSocketClientOptions::default()
    };
    assert!(matches!(
        validate_client_options(&invalid_client),
        Err(WebSocketRuntimeError::InvalidOptions)
    ));
    assert_eq!(
        WebSocketHandlerResult::send_many(vec![Frame::text("a"), Frame::binary(vec![1])])
            .frames
            .len(),
        2
    );
    assert!(
        WebSocketHandlerResult::close(Some(1000), "done")
            .unwrap()
            .close
    );
    let error = WebSocketRuntimeError::Protocol(WebSocketError::InvalidHandshake);
    assert_eq!(error.to_string(), "websocket runtime: protocol failure");
}
