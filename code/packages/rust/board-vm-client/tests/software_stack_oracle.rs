//! Literal end-to-end oracle through the public Rust client and loopback board.
//! Expected bytes and observations below are deliberately independent literals.
use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};
use board_vm_loopback::{FakeEvent, LoopbackBoard};
use board_vm_protocol::RunStatus;
use board_vm_runtime::{GpioMode, Level};

struct Adapter {
    board: LoopbackBoard<256, 8, 8>,
    scratch: [u8; 256],
    requests: Vec<(u8, Vec<u8>)>,
    responses: Vec<(u8, Vec<u8>)>,
    board_responses: Vec<(u8, Vec<u8>)>,
    board_response_envelopes: Vec<(u8, u8, u16)>,
    response_envelopes: Vec<(u8, u8, u16)>,
    corrupt_chunk: bool,
    extra_pong: bool,
}
impl RawFrameTransport for Adapter {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response: &mut [u8],
    ) -> Result<usize, TransportError> {
        let decoded = board_vm_protocol::decode_frame(request).map_err(|_| TransportError::Io)?;
        let mut rewritten = [0u8; 768];
        let request_bytes = if decoded.message_type.0 == 0x06 && self.corrupt_chunk {
            let mut payload = decoded.payload.to_vec();
            payload[17] ^= 1; // byte 10 of the module after its 7-byte chunk header
            let mut payload_frame = [0u8; 128];
            let payload_len = board_vm_protocol::encode_program_chunk(
                &board_vm_protocol::ProgramChunk {
                    program_id: 1,
                    offset: 0,
                    bytes: &payload[7..],
                },
                &mut payload_frame,
            )
            .map_err(|_| TransportError::Io)?;
            let frame_len = board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags: decoded.flags,
                    message_type: decoded.message_type,
                    request_id: decoded.request_id,
                    payload: &payload_frame[..payload_len],
                },
                &mut rewritten,
            )
            .map_err(|_| TransportError::Io)?;
            &rewritten[..frame_len]
        } else {
            request
        };
        let sent =
            board_vm_protocol::decode_frame(request_bytes).map_err(|_| TransportError::Io)?;
        self.requests
            .push((sent.message_type.0, sent.payload.to_vec()));
        let len = self
            .board
            .handle_raw_frame(request_bytes, &mut self.scratch, response)
            .map_err(|_| TransportError::Io)?;
        let (flags, message_type, request_id) = {
            let decoded = board_vm_protocol::decode_frame(&response[..len])
                .map_err(|_| TransportError::Io)?;
            let payload = decoded.payload.to_vec();
            self.board_responses.push((decoded.message_type.0, payload));
            self.board_response_envelopes.push((
                decoded.flags,
                decoded.message_type.0,
                decoded.request_id,
            ));
            (decoded.flags, decoded.message_type, decoded.request_id)
        };
        let relayed_len = if message_type.0 == 0x15 && self.extra_pong {
            board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags,
                    message_type,
                    request_id,
                    payload: &[0xA5],
                },
                response,
            )
            .map_err(|_| TransportError::Io)?
        } else if message_type.0 == 0x06 && self.corrupt_chunk {
            // The board ACKs the changed request verbatim. Record that actual ACK,
            // then relay the original request payload to isolate the board END guard.
            let original =
                board_vm_protocol::decode_frame(request).map_err(|_| TransportError::Io)?;
            board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags,
                    message_type,
                    request_id,
                    payload: original.payload,
                },
                response,
            )
            .map_err(|_| TransportError::Io)?
        } else {
            len
        };
        let relayed = board_vm_protocol::decode_frame(&response[..relayed_len])
            .map_err(|_| TransportError::Io)?;
        self.response_envelopes
            .push((relayed.flags, relayed.message_type.0, relayed.request_id));
        self.responses
            .push((relayed.message_type.0, relayed.payload.to_vec()));
        Ok(relayed_len)
    }
}

const BLINK: [u8; 36] = [
    0x42, 0x56, 0x4d, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1a, 0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, 0x20,
    0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40,
    0x10, 0x30, 0xec, 0x00,
];

#[test]
fn literal_blink_stack_trace_ping_stop_and_reset() {
    let adapter = Adapter {
        board: LoopbackBoard::new(),
        scratch: [0; 256],
        requests: Vec::new(),
        responses: Vec::new(),
        board_responses: Vec::new(),
        board_response_envelopes: Vec::new(),
        response_envelopes: Vec::new(),
        corrupt_chunk: false,
        extra_pong: false,
    };
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(adapter);
    client.reset_vm().unwrap();
    assert!(
        client.transport().board.fake_hal().events().is_empty(),
        "a fresh idle reset is a successful no-op"
    );
    let hello = client.hello(0x0102_0304).unwrap();
    assert_eq!(
        (
            hello.selected_version,
            hello.board_name.as_str(),
            hello.runtime_name.as_str(),
            hello.host_nonce,
            hello.board_nonce,
            hello.max_frame_payload
        ),
        (
            1,
            "loopback-uno-r4",
            "board-vm-loopback",
            0x0102_0304,
            0xB04D_1001,
            256
        ),
        "HELLO literal oracle"
    );
    let caps = client.query_caps().unwrap();
    assert_eq!(
        (
            caps.board_id.as_str(),
            caps.runtime_id.as_str(),
            caps.max_program_bytes,
            caps.max_stack_values,
            caps.max_handles,
            caps.supports_store_program
        ),
        ("loopback-uno-r4", "board-vm-loopback", 256, 8, 8, false),
        "CAPS literal header"
    );
    assert_eq!(
        caps.capabilities
            .iter()
            .map(|c| (c.id, c.version, c.flags, c.name.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (1, 1, 1, "gpio.open"),
            (2, 1, 1, "gpio.write"),
            (3, 1, 1, "gpio.read"),
            (4, 1, 1, "gpio.close"),
            (16, 1, 1, "time.sleep_ms"),
            (0x7001, 1, 2, "program.ram_exec")
        ],
        "ordered CAPS descriptors"
    );
    let upload = client.upload_program(1, &BLINK).unwrap();
    assert_eq!(
        (upload.program_id, upload.total_len, upload.program_crc32),
        (1, 36, 0xBAD6_949E),
        "literal module length and independently fixed IEEE CRC-32"
    );
    let requests = &client.transport().requests;
    assert_eq!(
        requests.iter().filter(|(kind, _)| *kind == 0x06).count(),
        1,
        "the literal upload uses one PROGRAM_CHUNK"
    );
    assert_eq!(
        requests.iter().find(|(kind, _)| *kind == 0x06).unwrap().1,
        [
            &[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x24][..],
            BLINK.as_slice()
        ]
        .concat(),
        "PROGRAM_CHUNK payload contains offset zero and the exact 36 literal bytes"
    );

    let run1 = client.run(1, 0x05, 14, 0).unwrap();
    assert_eq!(
        (
            run1.program_id,
            run1.status,
            run1.instructions_executed,
            run1.elapsed_ms,
            run1.stack_depth,
            run1.open_handles,
            run1.returns.as_slice()
        ),
        (1, RunStatus::Running, 14, 500, 1, 1, &[][..]),
        "first blink run report"
    );
    let hal = client.transport().board.fake_hal();
    assert_eq!(
        hal.events(),
        &[
            FakeEvent::GpioOpen {
                pin: 13,
                mode: GpioMode::Output,
                token: 1
            },
            FakeEvent::GpioWrite {
                token: 1,
                level: Level::High
            },
            FakeEvent::SleepMs(250),
            FakeEvent::GpioWrite {
                token: 1,
                level: Level::Low
            },
            FakeEvent::SleepMs(250)
        ],
        "first run exact HAL ledger"
    );
    assert_eq!(hal.now_ms(), 500, "first run fake clock");
    assert!(!hal.observer_overflowed());
    assert_eq!(hal.dropped_event_count(), 0);
    let first_ledger = vec![
        FakeEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
            token: 1,
        },
        FakeEvent::GpioWrite {
            token: 1,
            level: Level::High,
        },
        FakeEvent::SleepMs(250),
        FakeEvent::GpioWrite {
            token: 1,
            level: Level::Low,
        },
        FakeEvent::SleepMs(250),
    ];
    client.ping().unwrap();
    assert_eq!(
        client.transport().requests.last().unwrap(),
        &(0x14, vec![]),
        "legacy PING request is empty"
    );
    assert_eq!(
        client.transport().responses.last().unwrap(),
        &(0x15, vec![]),
        "legacy PONG response is empty"
    );
    assert_eq!(
        client.transport().board.fake_hal().events(),
        first_ledger.as_slice(),
        "legacy empty PING/PONG preserves exact HAL ledger"
    );
    assert_eq!(
        client.transport().board.fake_hal().now_ms(),
        500,
        "legacy empty PING/PONG preserves clock"
    );
    let stop = client.stop().unwrap();
    assert_eq!(
        (
            stop.program_id,
            stop.status,
            stop.instructions_executed,
            stop.elapsed_ms,
            stop.stack_depth,
            stop.open_handles,
            stop.returns.as_slice()
        ),
        (1, RunStatus::Stopped, 0, 500, 0, 0, &[][..]),
        "stop report and cleanup"
    );
    let after_stop = [
        first_ledger.clone(),
        vec![FakeEvent::GpioClose { token: 1 }],
    ]
    .concat();
    assert_eq!(
        client.transport().board.fake_hal().events(),
        after_stop.as_slice(),
        "stop appends only Close(1)"
    );
    let run2 = client.run(1, 0x05, 14, 0).unwrap();
    assert_eq!(
        (
            run2.program_id,
            run2.status,
            run2.instructions_executed,
            run2.elapsed_ms,
            run2.stack_depth,
            run2.open_handles,
            run2.returns.as_slice()
        ),
        (1, RunStatus::Running, 14, 1000, 1, 1, &[][..]),
        "second run keeps clock monotonic"
    );
    let second_trace = vec![
        FakeEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
            token: 2,
        },
        FakeEvent::GpioWrite {
            token: 2,
            level: Level::High,
        },
        FakeEvent::SleepMs(250),
        FakeEvent::GpioWrite {
            token: 2,
            level: Level::Low,
        },
        FakeEvent::SleepMs(250),
    ];
    let after_run2 = [after_stop.clone(), second_trace].concat();
    assert_eq!(
        client.transport().board.fake_hal().events(),
        after_run2.as_slice(),
        "second run exact token-2 trace"
    );
    client.reset_vm().unwrap();
    let hal = client.transport().board.fake_hal();
    let after_reset = [after_run2, vec![FakeEvent::GpioClose { token: 2 }]].concat();
    assert_eq!(
        hal.events(),
        after_reset.as_slice(),
        "RESET_VM appends only Close(2)"
    );
    client.reset_vm().unwrap();
    assert_eq!(
        client.transport().board.fake_hal().events(),
        after_reset.as_slice(),
        "idle RESET_VM is idempotent"
    );
    client.ping().unwrap();
    assert_eq!(
        client.transport().board.fake_hal().now_ms(),
        1000,
        "post-reset legacy PING keeps clock"
    );
    assert_eq!(
        client.transport().board.fake_hal().events(),
        after_reset.as_slice(),
        "post-reset PING preserves exact HAL ledger"
    );
    assert!(!client.transport().board.fake_hal().observer_overflowed());
    assert_eq!(client.transport().board.fake_hal().dropped_event_count(), 0);
}

/// Fixed valid RUN_REPORT bytes are the oracle; only status byte 2 varies.
struct RunReportReply {
    status: u8,
}
impl RawFrameTransport for RunReportReply {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response: &mut [u8],
    ) -> Result<usize, TransportError> {
        let request = board_vm_protocol::decode_frame(request).map_err(|_| TransportError::Io)?;
        let mut payload = [
            0x07, 0x00, 0x00, 0xE3, 0x03, 0x00, 0x00, 0xF9, 0x00, 0x00, 0x00, 0x02, 0x01, 0x00,
        ];
        payload[2] = self.status;
        board_vm_protocol::encode_frame(
            &board_vm_protocol::Frame {
                flags: board_vm_protocol::FLAG_IS_RESPONSE,
                message_type: board_vm_protocol::MessageType::RUN_REPORT,
                request_id: request.request_id,
                payload: &payload,
            },
            response,
        )
        .map_err(|_| TransportError::Io)
    }
}

#[test]
fn every_run_status_byte_has_the_literal_public_client_outcome() {
    use board_vm_client::ClientError;
    use board_vm_protocol::{ProtocolError, RunStatus};
    let expected = [
        RunStatus::Halted,
        RunStatus::Running,
        RunStatus::Stopped,
        RunStatus::BudgetExceeded,
        RunStatus::Faulted,
    ];
    for raw in u8::MIN..=u8::MAX {
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(RunReportReply { status: raw });
        let actual = client.run(7, 0, 1, 0);
        if raw < 5 {
            assert_eq!(
                actual.unwrap().status,
                expected[raw as usize],
                "RUN status byte {raw}"
            );
        } else {
            assert_eq!(
                actual,
                Err(ClientError::Protocol(ProtocolError::UnsupportedValue(raw))),
                "RUN status byte {raw}"
            );
        }
    }
}

#[test]
fn crc_guard_rejects_changed_chunk_at_program_end() {
    use board_vm_client::ClientError;
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(Adapter {
        board: LoopbackBoard::new(),
        scratch: [0; 256],
        requests: Vec::new(),
        responses: Vec::new(),
        board_responses: Vec::new(),
        board_response_envelopes: Vec::new(),
        response_envelopes: Vec::new(),
        corrupt_chunk: true,
        extra_pong: false,
    });
    client.hello(0x01020304).unwrap();
    client.query_caps().unwrap();
    let original = BLINK.to_vec();
    let mut sent = original.clone();
    sent[10] ^= 1;
    assert_ne!(
        sent, original,
        "the injected PROGRAM_CHUNK differs while BEGIN CRC stays fixed"
    );
    let result = client.upload_program(1, &BLINK);
    assert_eq!(
        client
            .transport()
            .requests
            .iter()
            .filter(|(kind, _)| *kind == 0x06)
            .count(),
        1,
        "corrupt chunk reaches one ACK"
    );
    let sent = client
        .transport()
        .requests
        .iter()
        .find(|(kind, _)| *kind == 0x06)
        .unwrap();
    assert_eq!(
        sent.1,
        [
            &[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x24][..],
            &BLINK[..10],
            &[BLINK[10] ^ 1][..],
            &BLINK[11..]
        ]
        .concat(),
        "PROGRAM_CHUNK differs only at literal pin byte 10"
    );
    assert_eq!(
        client
            .transport()
            .requests
            .iter()
            .find(|(kind, _)| *kind == 0x05)
            .unwrap()
            .1,
        vec![0x01, 0x00, 0x01, 0x24, 0x00, 0x00, 0x00, 0x9E, 0x94, 0xD6, 0xBA],
        "PROGRAM_BEGIN retains independent literal CRC"
    );
    assert_eq!(
        client
            .transport()
            .requests
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<Vec<_>>(),
        vec![0x01, 0x03, 0x05, 0x06, 0x07],
        "valid one-chunk exchange reaches PROGRAM_END"
    );
    assert_eq!(
        client.transport().board_responses[3].1,
        [
            &[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x24][..],
            &BLINK[..10],
            &[BLINK[10] ^ 1][..],
            &BLINK[11..]
        ]
        .concat(),
        "board's actual CHUNK ACK echoes the changed module byte"
    );
    assert_eq!(
        client.transport().responses[3].1,
        [
            &[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x24][..],
            BLINK.as_slice()
        ]
        .concat(),
        "isolating relay restores only the original ACK payload"
    );
    assert_eq!(
        client.transport().board_response_envelopes[3],
        (board_vm_protocol::FLAG_IS_RESPONSE, 0x06, 4),
        "board CHUNK ACK has the expected response envelope"
    );
    assert_eq!(
        client.transport().response_envelopes[3],
        client.transport().board_response_envelopes[3],
        "relay preserves response flags, type, and request ID"
    );
    match result {
        Err(ClientError::Board(error)) => {
            assert_eq!(error.code, 0x0200);
            assert_eq!(error.request_id, 5);
            assert_eq!(error.program_id, 0xFFFF);
            assert_eq!(error.bytecode_offset, 0xFFFF_FFFF);
            assert_eq!(error.message, "invalid program");
        }
        other => panic!("PROGRAM_END CRC guard rejects changed chunk: {other:?}"),
    }
}

#[test]
fn ping_rejects_nonempty_legacy_pong() {
    use board_vm_client::ClientError;
    use board_vm_protocol::ProtocolError;
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(Adapter {
        board: LoopbackBoard::new(),
        scratch: [0; 256],
        requests: Vec::new(),
        responses: Vec::new(),
        board_responses: Vec::new(),
        board_response_envelopes: Vec::new(),
        response_envelopes: Vec::new(),
        corrupt_chunk: false,
        extra_pong: true,
    });
    client.hello(0x01020304).unwrap();
    assert_eq!(
        client.ping(),
        Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch)),
        "PING rejects extra PONG payload byte"
    );
    assert_eq!(
        client.transport().responses.last().unwrap(),
        &(0x15, vec![0xA5]),
        "injected PONG is framed with a valid outer CRC"
    );
}

/// Exercise the runtime boundary directly because LoopbackBoard intentionally
/// normalizes runtime errors into one public board error code.
#[test]
fn every_gpio_mode_byte_is_typed_before_any_unsupported_open() {
    use board_vm_loopback::FakeHal;
    use board_vm_runtime::{Runtime, RuntimeErrorKind};
    for mode in u8::MIN..=u8::MAX {
        let mut runtime: Runtime<FakeHal, 8, 8> = Runtime::new(FakeHal::new());
        let code = [0x12, 13, 0x12, mode, 0x40, 1, 0x00]; // PUSH_U8 pin, PUSH_U8 mode, CALL_U8 gpio.open, HALT
        let result = runtime.run_code(&code, 4);
        match mode {
            0 | 1 => {
                assert!(result.is_ok(), "supported GPIO mode {mode}");
                let expected = FakeEvent::GpioOpen {
                    pin: 13,
                    mode: if mode == 0 {
                        GpioMode::Input
                    } else {
                        GpioMode::Output
                    },
                    token: 1,
                };
                // The halt (without keep) releases the open pin (BVM22).
                assert_eq!(
                    runtime.hal().events(),
                    &[expected, FakeEvent::GpioClose { token: 1 }],
                    "GPIO mode {mode} exact open event, then its release"
                );
                assert!(!runtime.holds_resources());
            }
            2 | 3 => {
                let error = result.unwrap_err();
                assert_eq!(
                    (error.ip, error.kind),
                    (4, RuntimeErrorKind::UnsupportedMode),
                    "valid BVM02 mode unsupported by this FakeHal: {mode}"
                );
                assert!(
                    runtime.hal().events().is_empty(),
                    "unsupported FakeHal mode {mode} must not open a pin"
                );
            }
            _ => {
                let error = result.unwrap_err();
                assert_eq!(
                    (error.ip, error.kind),
                    (4, RuntimeErrorKind::TypeMismatch),
                    "invalid GPIO mode byte {mode}"
                );
                assert!(
                    runtime.hal().events().is_empty(),
                    "invalid mode {mode} must not open a pin"
                );
            }
        }
    }
}

/// The transport supplies a framed HELLO_ACK so these checks cross the public
/// client boundary while keeping the accepted version literal (BVM01 v1).
struct HelloReply {
    selected: u8,
    nonce: u32,
}
impl RawFrameTransport for HelloReply {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response: &mut [u8],
    ) -> Result<usize, TransportError> {
        use board_vm_protocol::{
            decode_frame, encode_frame, encode_hello_ack, Frame, HelloAck, MessageType,
            FLAG_IS_RESPONSE,
        };
        let request = decode_frame(request).map_err(|_| TransportError::Io)?;
        let mut payload = [0u8; 128];
        let len = encode_hello_ack(
            &HelloAck {
                selected_version: self.selected,
                board_name: "oracle",
                runtime_name: "oracle",
                host_nonce: self.nonce,
                board_nonce: 0xB04D_1001,
                max_frame_payload: 256,
            },
            &mut payload,
        )
        .map_err(|_| TransportError::Io)?;
        encode_frame(
            &Frame {
                flags: FLAG_IS_RESPONSE,
                message_type: MessageType::HELLO_ACK,
                request_id: request.request_id,
                payload: &payload[..len],
            },
            response,
        )
        .map_err(|_| TransportError::Io)
    }
}

#[test]
fn every_selected_version_byte_obeys_literal_v1_offer() {
    use board_vm_client::ClientError;
    use board_vm_protocol::ProtocolError;
    for selected in u8::MIN..=u8::MAX {
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(HelloReply {
            selected,
            nonce: 0xA5C3_9E71,
        });
        let actual = client.hello(0xA5C3_9E71);
        if selected == 1 {
            assert_eq!(actual.unwrap().selected_version, 1);
        } else {
            assert_eq!(
                actual,
                Err(ClientError::Protocol(ProtocolError::UnsupportedVersion(
                    selected
                ))),
                "selected version {selected}"
            );
        }
    }
}

#[test]
fn nonce_boundaries_and_all_one_bit_mismatches_are_checked() {
    use board_vm_client::ClientError;
    for nonce in [0, 1, u32::MAX] {
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(HelloReply { selected: 1, nonce });
        assert_eq!(
            client.hello(nonce).unwrap().host_nonce,
            nonce,
            "nonce boundary {nonce}"
        );
    }
    const EXPECTED: u32 = 0xA5C3_9E71;
    for bit in 0..32 {
        let actual = EXPECTED ^ (1u32 << bit);
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(HelloReply {
            selected: 1,
            nonce: actual,
        });
        assert_eq!(
            client.hello(EXPECTED),
            Err(ClientError::HelloNonceMismatch {
                expected: EXPECTED,
                actual
            }),
            "nonce one-bit mismatch {bit}"
        );
    }
}
