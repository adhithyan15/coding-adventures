use compute_ir::BufferId;
use executor_protocol::{
    BufferDataView, BufferViewError, ExecutorRequest, ExecutorResponse, MessageFrame, MessageKind,
    UploadBufferView, WireError,
};

fn u64_digit_bytes(mut value: u64, minimum_digits: usize) -> Vec<u8> {
    let mut digits = Vec::new();
    while value != 0 {
        digits.push((value % 128) as u8);
        value /= 128;
    }
    digits.resize(minimum_digits.max(digits.len()), 0);
    let last = digits.pop().expect("positive minimum digit count");
    digits.iter_mut().for_each(|digit| *digit += 128);
    digits.push(last);
    digits
}

fn payload(offset: Option<u64>, length: u64, minimum_digits: usize, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![if offset.is_some() { 3 } else { 5 }];
    bytes.extend(0xfedc_ba98_7654_3210_u64.to_le_bytes());
    if let Some(offset) = offset {
        bytes.extend(offset.to_le_bytes());
    }
    bytes.extend(u64_digit_bytes(length, minimum_digits));
    bytes.extend_from_slice(data);
    bytes
}

const WIRE_BUFFER: BufferId = BufferId(0xfedc_ba98_7654_3210);

#[test]
fn borrows_exact_unaligned_bytes_from_existing_wire_encoder() {
    let data = [0x80, 0xff, 0, 0, 128, 1, 0, 0, 160];
    let request = ExecutorRequest::UploadBuffer {
        buffer: WIRE_BUFFER,
        offset: 0x1234_5678_abcd,
        data: data.to_vec(),
    };
    let response = ExecutorResponse::BufferData {
        buffer: WIRE_BUFFER,
        data: data.to_vec(),
    };
    let req = MessageFrame::request(99, &request);
    let reply = MessageFrame::response(99, &response);
    let mut unaligned = vec![0x29];
    unaligned.extend(&req.payload);
    let view =
        UploadBufferView::from_payload(req.kind, &unaligned[1..], data.len() as u64).unwrap();
    assert_eq!(view.buffer, WIRE_BUFFER);
    assert_eq!(view.offset, 0x1234_5678_abcd);
    assert_eq!(view.data, data);
    assert_eq!(view.data.as_ptr(), unaligned[1 + 18..].as_ptr());
    let view = BufferDataView::from_payload(reply.kind, &reply.payload, data.len() as u64).unwrap();
    assert_eq!(view.buffer, WIRE_BUFFER);
    assert_eq!(view.data, data);
    assert_eq!(view.data.as_ptr(), reply.payload[10..].as_ptr());
    assert_eq!(req.as_request(), Ok(request));
    assert_eq!(reply.as_response(), Ok(response));
}

#[test]
fn rejects_wrong_direction_before_touching_payload_and_reports_wrong_tag() {
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Response, &[], 0),
        Err(BufferViewError::WrongKind {
            expected: MessageKind::Request,
            actual: MessageKind::Response,
        })
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Event, &[0xff], 0),
        Err(BufferViewError::WrongKind {
            expected: MessageKind::Response,
            actual: MessageKind::Event,
        })
    );
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &[2], 0),
        Err(BufferViewError::Wire(WireError::UnknownTag {
            what: "UploadBuffer",
            tag: 2,
        }))
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &[4], 0),
        Err(BufferViewError::Wire(WireError::UnknownTag {
            what: "BufferData",
            tag: 4,
        }))
    );
}

#[test]
fn requires_exact_payload_bytes_and_accepts_exact_cap() {
    let data = [1, 2, 3, 4, 5];
    let mut up = payload(Some(42), 5, 3, &data);
    let mut down = payload(None, 5, 3, &data);
    for i in 0..up.len() {
        assert_eq!(
            UploadBufferView::from_payload(MessageKind::Request, &up[..i], 5),
            Err(BufferViewError::Wire(WireError::UnexpectedEof))
        );
    }
    for i in 0..down.len() {
        assert_eq!(
            BufferDataView::from_payload(MessageKind::Response, &down[..i], 5),
            Err(BufferViewError::Wire(WireError::UnexpectedEof))
        );
    }
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &up, 5)
            .unwrap()
            .data,
        data
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &down, 5)
            .unwrap()
            .data,
        data
    );
    let low_cap = Err(BufferViewError::DataLimitExceeded {
        data_len: 5,
        max_data_len: 4,
    });
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &up[..up.len() - 5], 4),
        low_cap
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &down[..down.len() - 5], 4),
        Err(BufferViewError::DataLimitExceeded {
            data_len: 5,
            max_data_len: 4
        })
    );
    up.push(0);
    down.push(0);
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &up, 5),
        Err(BufferViewError::Wire(WireError::TrailingBytes))
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &down, 5),
        Err(BufferViewError::Wire(WireError::TrailingBytes))
    );
}

#[test]
fn checks_upload_half_open_extent_without_requiring_a_live_buffer() {
    let maximum = u64::MAX;
    let one_byte = payload(Some(maximum - 1), 1, 1, &[0]);
    let empty = payload(Some(maximum), 0, 2, &[]);
    let crossing = payload(Some(maximum), 1, 1, &[]);
    let bound = UploadBufferView::from_payload(MessageKind::Request, &one_byte, 1).unwrap();
    assert_eq!(bound.offset + bound.data.len() as u64, maximum);
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &empty, 0).unwrap(),
        UploadBufferView {
            buffer: WIRE_BUFFER,
            offset: maximum,
            data: &[]
        }
    );
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &crossing, 1),
        Err(BufferViewError::UploadOffsetOverflow {
            offset: maximum,
            data_len: 1
        })
    );
    assert_eq!(
        UploadBufferView::from_payload(MessageKind::Request, &crossing, 0),
        Err(BufferViewError::DataLimitExceeded {
            data_len: 1,
            max_data_len: 0
        })
    );
}

#[test]
fn strict_length_check_never_normalizes_an_overflowing_tenth_byte() {
    let mut bytes = payload(None, 0, 10, &[]);
    for last in 0_u8..=255 {
        bytes[18] = last;
        let expected = match last {
            0 => Ok(BufferDataView {
                buffer: WIRE_BUFFER,
                data: &[],
            }),
            1 => Err(BufferViewError::DataLengthOverflow {
                prefix_len: 19,
                data_len: 1_u64 << 63,
            }),
            _ => Err(BufferViewError::Wire(WireError::OversizedVarint)),
        };
        assert_eq!(
            BufferDataView::from_payload(MessageKind::Response, &bytes, 0),
            expected,
            "terminal byte {last}",
        );
    }
    bytes[18] = 2;
    let legacy = MessageFrame {
        format_version: 1,
        kind: MessageKind::Response,
        correlation_id: 1,
        payload: bytes,
    };
    assert_eq!(
        legacy.as_response(),
        Ok(ExecutorResponse::BufferData {
            buffer: WIRE_BUFFER,
            data: vec![]
        })
    );
    assert_eq!(
        BufferDataView::from_payload(legacy.kind, &legacy.payload, 0),
        Err(BufferViewError::Wire(WireError::OversizedVarint))
    );
}

#[test]
fn validates_complete_slice_extent_before_caller_cap_and_body() {
    let limit = isize::MAX as u64;
    let prefix_len = payload(None, limit, 1, &[]).len();
    let exact_length = limit - prefix_len as u64;
    let exact = payload(None, exact_length, 1, &[]);
    assert_eq!(exact.len(), prefix_len);
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &exact, exact_length),
        Err(BufferViewError::Wire(WireError::UnexpectedEof))
    );
    assert_eq!(
        BufferDataView::from_payload(MessageKind::Response, &exact, exact_length - 1),
        Err(BufferViewError::DataLimitExceeded {
            data_len: exact_length,
            max_data_len: exact_length - 1
        })
    );
    for data_len in [exact_length + 1, usize::MAX as u64, u64::MAX] {
        let over = payload(None, data_len, 1, &[]);
        assert_eq!(
            BufferDataView::from_payload(MessageKind::Response, &over, 0),
            Err(BufferViewError::DataLengthOverflow {
                prefix_len: over.len(),
                data_len
            })
        );
    }
}

#[test]
fn generated_upload_and_download_views_match_independent_integer_conditions() {
    let mut state = 0xe3a3_69ac_4d92_8b1f_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for case in 0..4096 {
        let data = vec![(next() % 256) as u8; (next() % 32) as usize];
        let declared = if case % 4 == 0 { next() } else { next() % 33 };
        let cap = if case % 3 == 0 { next() % 33 } else { declared };
        let offset = if case % 2 == 0 {
            u64::MAX - next() % 33
        } else {
            next()
        };
        let digits = 1 + (next() % 10) as usize;
        let upload = payload(Some(offset), declared, digits, &data);
        let body = payload(None, declared, digits, &data);
        let expected_failure = |prefix_len, offset: Option<u64>| {
            if (prefix_len as u128) + u128::from(declared) > isize::MAX as u128 {
                Some(BufferViewError::DataLengthOverflow {
                    prefix_len,
                    data_len: declared,
                })
            } else if declared > cap {
                Some(BufferViewError::DataLimitExceeded {
                    data_len: declared,
                    max_data_len: cap,
                })
            } else if let Some(offset) = offset
                .filter(|&offset| u128::from(offset) + u128::from(declared) > u128::from(u64::MAX))
            {
                Some(BufferViewError::UploadOffsetOverflow {
                    offset,
                    data_len: declared,
                })
            } else if declared > data.len() as u64 {
                Some(BufferViewError::Wire(WireError::UnexpectedEof))
            } else if declared < data.len() as u64 {
                Some(BufferViewError::Wire(WireError::TrailingBytes))
            } else {
                None
            }
        };
        let expected_upload = expected_failure(upload.len() - data.len(), Some(offset)).map_or(
            Ok(UploadBufferView {
                buffer: WIRE_BUFFER,
                offset,
                data: &data,
            }),
            Err,
        );
        let expected_body = expected_failure(body.len() - data.len(), None).map_or(
            Ok(BufferDataView {
                buffer: WIRE_BUFFER,
                data: &data,
            }),
            Err,
        );
        assert_eq!(
            UploadBufferView::from_payload(MessageKind::Request, &upload, cap),
            expected_upload
        );
        assert_eq!(
            BufferDataView::from_payload(MessageKind::Response, &body, cap),
            expected_body
        );
    }
}
