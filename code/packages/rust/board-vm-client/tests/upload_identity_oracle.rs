//! Literal public-client oracle for BVM01/BVM04e upload response identity.
use board_vm_client::{
    BoardVmClient, ClientError, RawFrameTransport, TransportError, UploadReport,
};
use board_vm_loopback::LoopbackBoard;
use board_vm_protocol::{decode_frame, encode_frame, Frame, MessageType, ProtocolError};

const BLINK: [u8; 36] = [
    0x42, 0x56, 0x4d, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1a, 0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, 0x20,
    0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40,
    0x10, 0x30, 0xec, 0x00,
];
const BEGIN_ACK: [u8; 11] = [0x34, 0x12, 0x01, 0x24, 0, 0, 0, 0x9e, 0x94, 0xd6, 0xba];
const CHUNK_HEADER: [u8; 7] = [0x34, 0x12, 0, 0, 0, 0, 0x24];
const PROGRAM_ID: u16 = 0x1234;
const BEGIN: u8 = 0x05;
const CHUNK: u8 = 0x06;
const END: u8 = 0x07;

#[derive(Clone, Copy)]
enum Mutation {
    None,
    BeginId,
    BeginFormat,
    BeginLength(u32),
    BeginCrc(u32),
    ChunkId,
    ChunkOffset,
    ChunkLength,
    ChunkShort,
    ChunkBit(usize, u8),
    EndId,
}

struct Adapter {
    board: LoopbackBoard<256, 8, 8>,
    scratch: [u8; 256],
    mutation: Mutation,
    requests: Vec<(u8, u16)>,
    wire_requests: Vec<(u8, u8, u16, Vec<u8>)>,
    queued_end_response: Option<(u8, u8, u16, Vec<u8>)>,
    board_responses: Vec<(u8, u16, Vec<u8>)>,
    responses: Vec<(u8, u16, Vec<u8>)>,
    board_flags: Vec<u8>,
    response_flags: Vec<u8>,
}

impl Adapter {
    fn new(mutation: Mutation) -> Self {
        Self {
            board: LoopbackBoard::new(),
            scratch: [0; 256],
            mutation,
            requests: Vec::new(),
            wire_requests: Vec::new(),
            queued_end_response: if matches!(mutation, Mutation::ChunkShort) {
                Some((0x02, END, 5, vec![0x34, 0x12]))
            } else {
                None
            },
            board_responses: Vec::new(),
            responses: Vec::new(),
            board_flags: Vec::new(),
            response_flags: Vec::new(),
        }
    }

    fn mutates(&self, message_type: u8) -> bool {
        matches!(
            (self.mutation, message_type),
            (Mutation::BeginId, BEGIN)
                | (Mutation::BeginFormat, BEGIN)
                | (Mutation::BeginLength(_), BEGIN)
                | (Mutation::BeginCrc(_), BEGIN)
                | (Mutation::ChunkId, CHUNK)
                | (Mutation::ChunkOffset, CHUNK)
                | (Mutation::ChunkLength, CHUNK)
                | (Mutation::ChunkShort, CHUNK)
                | (Mutation::ChunkBit(_, _), CHUNK)
                | (Mutation::EndId, END)
        )
    }
}

impl RawFrameTransport for Adapter {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let request_frame = decode_frame(request).map_err(|_| TransportError::Io)?;
        self.requests
            .push((request_frame.message_type.0, request_frame.request_id));
        self.wire_requests.push((
            request_frame.flags,
            request_frame.message_type.0,
            request_frame.request_id,
            request_frame.payload.to_vec(),
        ));
        if request_frame.message_type.0 == END {
            if let Some((flags, message_type, request_id, payload)) =
                self.queued_end_response.take()
            {
                let encoded_len = encode_frame(
                    &Frame {
                        flags,
                        message_type: MessageType(message_type),
                        request_id,
                        payload: &payload,
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)?;
                let queued =
                    decode_frame(&response_out[..encoded_len]).map_err(|_| TransportError::Io)?;
                self.response_flags.push(queued.flags);
                self.responses.push((
                    queued.message_type.0,
                    queued.request_id,
                    queued.payload.to_vec(),
                ));
                return Ok(encoded_len);
            }
        }

        let original_len = self
            .board
            .handle_raw_frame(request, &mut self.scratch, response_out)
            .map_err(|_| TransportError::Io)?;
        let (response_flags, response_type, response_id, mut payload) = {
            let original =
                decode_frame(&response_out[..original_len]).map_err(|_| TransportError::Io)?;
            self.board_flags.push(original.flags);
            self.board_responses.push((
                original.message_type.0,
                original.request_id,
                original.payload.to_vec(),
            ));
            if !self.mutates(original.message_type.0) {
                self.response_flags.push(original.flags);
                self.responses.push((
                    original.message_type.0,
                    original.request_id,
                    original.payload.to_vec(),
                ));
                return Ok(original_len);
            }
            (
                original.flags,
                original.message_type,
                original.request_id,
                original.payload.to_vec(),
            )
        };
        match self.mutation {
            Mutation::BeginId => payload[0] ^= 1,
            Mutation::BeginFormat => payload[2] = 0x02,
            Mutation::BeginLength(value) => payload[3..7].copy_from_slice(&value.to_le_bytes()),
            Mutation::BeginCrc(value) => payload[7..11].copy_from_slice(&value.to_le_bytes()),
            Mutation::ChunkId => payload[0] ^= 1,
            Mutation::ChunkOffset => payload[2] = 1,
            Mutation::ChunkLength => {
                payload[6] = 37;
                payload.push(0);
            }
            Mutation::ChunkShort => {
                payload[6] = 35;
                payload.pop();
            }
            Mutation::ChunkBit(byte, bit) => payload[7 + byte] ^= 1 << bit,
            Mutation::EndId => payload[0] ^= 1,
            Mutation::None => unreachable!(),
        }

        let encoded_len = encode_frame(
            &Frame {
                flags: response_flags,
                message_type: response_type,
                request_id: response_id,
                payload: &payload,
            },
            response_out,
        )
        .map_err(|_| TransportError::Io)?;
        let injected =
            decode_frame(&response_out[..encoded_len]).map_err(|_| TransportError::Io)?;
        self.response_flags.push(injected.flags);
        self.responses.push((
            injected.message_type.0,
            injected.request_id,
            injected.payload.to_vec(),
        ));
        Ok(encoded_len)
    }
}

type Client = BoardVmClient<Adapter, 512, 768, 768>;

fn prepared_client(mutation: Mutation) -> Client {
    let mut client = BoardVmClient::new(Adapter::new(mutation));
    client.hello(0x0102_0304).unwrap();
    client.query_caps().unwrap();
    client
}

fn assert_begin_mismatch(result: Result<UploadReport, ClientError>) {
    assert_eq!(
        result,
        Err(ClientError::UnexpectedMessage {
            expected: MessageType::PROGRAM_BEGIN,
            actual: MessageType::PROGRAM_BEGIN,
        })
    );
}

fn assert_chunk_mismatch(result: Result<UploadReport, ClientError>) {
    assert_eq!(
        result,
        Err(ClientError::UnexpectedMessage {
            expected: MessageType::PROGRAM_CHUNK,
            actual: MessageType::PROGRAM_CHUNK,
        })
    );
}

fn assert_end_mismatch(result: Result<UploadReport, ClientError>) {
    assert_eq!(
        result,
        Err(ClientError::UnexpectedMessage {
            expected: MessageType::PROGRAM_END,
            actual: MessageType::PROGRAM_END,
        })
    );
}

#[test]
fn literal_upload_accepts_exact_begin_chunk_and_end_echoes() {
    let mut client = prepared_client(Mutation::None);
    let report = client.upload_program(PROGRAM_ID, &BLINK).unwrap();
    assert_eq!(
        report,
        UploadReport {
            program_id: PROGRAM_ID,
            total_len: 36,
            program_crc32: 0xBAD6_949E,
        }
    );
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3), (CHUNK, 4), (END, 5)]
    );
    assert_eq!(client.transport().responses[2].2.as_slice(), &BEGIN_ACK);
    assert_eq!(
        client.transport().responses[3].2,
        [&CHUNK_HEADER[..], &BLINK[..]].concat()
    );
    assert_eq!(client.transport().responses[4].2, vec![0x34, 0x12]);
    assert_eq!(
        &client.transport().wire_requests[2..],
        &[
            (
                0x01,
                BEGIN,
                3,
                vec![0x34, 0x12, 0x01, 0x24, 0, 0, 0, 0x9e, 0x94, 0xd6, 0xba]
            ),
            (0x01, CHUNK, 4, [&CHUNK_HEADER[..], &BLINK[..]].concat()),
            (0x01, END, 5, vec![0x34, 0x12]),
        ]
    );
}

#[test]
fn begin_echo_rejects_wrong_program_id() {
    let mut client = prepared_client(Mutation::BeginId);
    let result = client.upload_program(PROGRAM_ID, &BLINK);
    assert_begin_mismatch(result);
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3)]
    );
    assert_eq!(
        client.transport().board_responses[2].2.as_slice(),
        &BEGIN_ACK
    );
}

#[test]
fn begin_echo_rejects_wrong_total_length() {
    let mut client = prepared_client(Mutation::BeginLength(37));
    let result = client.upload_program(PROGRAM_ID, &BLINK);
    assert_begin_mismatch(result);
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3)]
    );
    assert_eq!(
        client.transport().board_responses[2].2.as_slice(),
        &BEGIN_ACK
    );
}

#[test]
fn begin_echo_rejects_wrong_crc32() {
    let mut client = prepared_client(Mutation::BeginCrc(0xBAD6_949F));
    let result = client.upload_program(PROGRAM_ID, &BLINK);
    assert_begin_mismatch(result);
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3)]
    );
    assert_eq!(
        client.transport().board_responses[2].2.as_slice(),
        &BEGIN_ACK
    );
}

#[test]
fn begin_format_preserves_unsupported_value_error() {
    let mut client = prepared_client(Mutation::BeginFormat);
    assert_eq!(
        client.upload_program(PROGRAM_ID, &BLINK),
        Err(ClientError::Protocol(ProtocolError::UnsupportedValue(2)))
    );
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3)]
    );
    assert_eq!(
        client.transport().board_responses[2].2.as_slice(),
        &BEGIN_ACK
    );
}

#[test]
fn begin_length_boundaries_and_one_bit_mismatches_are_checked() {
    let mut lengths = vec![0, 1, 35, 36, 37, u32::MAX];
    lengths.extend((0..32).map(|bit| 36 ^ (1u32 << bit)));
    for length in lengths {
        let mutation = if length == 36 {
            Mutation::None
        } else {
            Mutation::BeginLength(length)
        };
        let mut client = prepared_client(mutation);
        let result = client.upload_program(PROGRAM_ID, &BLINK);
        if length == 36 {
            assert_eq!(result.unwrap().total_len, 36);
            assert_eq!(client.transport().requests.len(), 5);
        } else {
            assert_begin_mismatch(result);
            assert_eq!(
                client.transport().requests,
                vec![(0x01, 1), (0x03, 2), (BEGIN, 3)],
                "BEGIN length {length}"
            );
            let mut expected = BEGIN_ACK;
            expected[3..7].copy_from_slice(&length.to_le_bytes());
            assert_eq!(
                client.transport().board_responses[2].2.as_slice(),
                &BEGIN_ACK
            );
            assert_eq!(client.transport().responses[2].2, expected);
            assert_eq!(
                client.transport().board_flags[2],
                client.transport().response_flags[2]
            );
        }
    }
}

#[test]
fn begin_crc32_one_bit_mismatches_are_checked() {
    for bit in 0..32 {
        let mut client = prepared_client(Mutation::BeginCrc(0xBAD6_949E ^ (1u32 << bit)));
        assert_begin_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
        assert_eq!(
            client.transport().requests,
            vec![(0x01, 1), (0x03, 2), (BEGIN, 3)],
            "CRC bit {bit}"
        );
        let mut expected = BEGIN_ACK;
        expected[7..11].copy_from_slice(&(0xBAD6_949E ^ (1u32 << bit)).to_le_bytes());
        assert_eq!(
            client.transport().board_responses[2].2.as_slice(),
            &BEGIN_ACK
        );
        assert_eq!(client.transport().responses[2].2.as_slice(), &expected);
        assert_eq!(
            client.transport().board_flags[2],
            client.transport().response_flags[2]
        );
    }
}

#[test]
fn chunk_echo_rejects_program_id_offset_and_length_mismatches() {
    for mutation in [
        Mutation::ChunkId,
        Mutation::ChunkOffset,
        Mutation::ChunkLength,
    ] {
        let mut client = prepared_client(mutation);
        assert_chunk_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
        assert_eq!(
            client.transport().requests,
            vec![(0x01, 1), (0x03, 2), (BEGIN, 3), (CHUNK, 4)]
        );
        assert_eq!(
            client.transport().board_responses[3].2,
            [&CHUNK_HEADER[..], &BLINK[..]].concat()
        );
    }
}

#[test]
fn chunk_echo_rejects_coherent_short_reply_and_preserves_queued_end() {
    let mut client = prepared_client(Mutation::ChunkShort);
    assert_chunk_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
    assert_eq!(
        &client.transport().wire_requests[2..],
        &[
            (
                0x01,
                BEGIN,
                3,
                vec![0x34, 0x12, 0x01, 0x24, 0, 0, 0, 0x9e, 0x94, 0xd6, 0xba]
            ),
            (0x01, CHUNK, 4, [&CHUNK_HEADER[..], &BLINK[..]].concat()),
        ]
    );
    let original_chunk = [&[0x34, 0x12, 0, 0, 0, 0, 0x24][..], &BLINK[..]].concat();
    let short_chunk = [&[0x34, 0x12, 0, 0, 0, 0, 35][..], &BLINK[..35]].concat();
    assert_eq!(client.transport().board_flags[3], 0x02);
    assert_eq!(
        client.transport().board_responses[3],
        (CHUNK, 4, original_chunk)
    );
    assert_eq!(client.transport().response_flags[3], 0x02);
    assert_eq!(client.transport().responses[3], (CHUNK, 4, short_chunk));
    assert_eq!(
        client.transport().queued_end_response.as_ref(),
        Some(&(0x02, END, 5, vec![0x34, 0x12]))
    );
    assert!(!client
        .transport()
        .requests
        .iter()
        .any(|(message_type, _)| *message_type == END));
}

#[test]
fn chunk_echo_rejects_same_length_byte_mismatch() {
    let mut client = prepared_client(Mutation::ChunkBit(10, 0));
    assert_chunk_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3), (CHUNK, 4)]
    );
    assert_eq!(
        client.transport().board_responses[3].2,
        [&CHUNK_HEADER[..], &BLINK[..]].concat()
    );
    assert_eq!(client.transport().responses[3].2[17], BLINK[10] ^ 1);
}

#[test]
fn chunk_echo_rejects_each_single_bit_byte_mismatch() {
    for byte in 0..BLINK.len() {
        for bit in 0..8 {
            let mut client = prepared_client(Mutation::ChunkBit(byte, bit));
            assert_chunk_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
            assert_eq!(
                client.transport().requests,
                vec![(0x01, 1), (0x03, 2), (BEGIN, 3), (CHUNK, 4)],
                "byte {byte}, bit {bit}"
            );
            let original = [&CHUNK_HEADER[..], &BLINK[..]].concat();
            let mut expected = original.clone();
            expected[7 + byte] ^= 1 << bit;
            assert_eq!(client.transport().board_responses[3].2, original);
            assert_eq!(client.transport().responses[3].2, expected);
            assert_eq!(
                client.transport().board_flags[3],
                client.transport().response_flags[3]
            );
        }
    }
}

#[test]
fn end_echo_rejects_wrong_program_id() {
    let mut client = prepared_client(Mutation::EndId);
    assert_end_mismatch(client.upload_program(PROGRAM_ID, &BLINK));
    assert_eq!(
        client.transport().requests,
        vec![(0x01, 1), (0x03, 2), (BEGIN, 3), (CHUNK, 4), (END, 5)]
    );
    assert_eq!(client.transport().board_flags[4], 0x02);
    assert_eq!(
        client.transport().board_responses[4],
        (END, 5, vec![0x34, 0x12])
    );
    assert_eq!(client.transport().response_flags[4], 0x02);
    assert_eq!(client.transport().responses[4], (END, 5, vec![0x35, 0x12]));
}
