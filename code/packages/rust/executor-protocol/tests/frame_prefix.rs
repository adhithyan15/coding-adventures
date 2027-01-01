use executor_protocol::{FramePrefix, FramePrefixError, MessageFrame, MessageKind, WireError};

const CORRELATION: u64 = 0xf8e6_d4c2_b0a9_8715;

fn encode_header(kind: u8, correlation: u64, mut length: u64, min_length_bytes: usize) -> Vec<u8> {
    let mut bytes = vec![1, kind];
    bytes.extend(correlation.to_le_bytes());
    let mut digits = Vec::new();
    while length != 0 {
        digits.push((length % 128) as u8);
        length /= 128;
    }
    digits.resize(min_length_bytes.max(digits.len()), 0);
    let terminal = digits.pop().expect("a length byte");
    bytes.extend(digits.into_iter().map(|digit| digit + 128));
    bytes.push(terminal);
    bytes
}

#[test]
fn complete_header_without_body_and_every_valid_partial_prefix() {
    let header = encode_header(1, CORRELATION, 128, 1);
    assert_eq!(header.len(), 12);
    for prefix_len in 0..header.len() {
        assert_eq!(
            MessageFrame::inspect_prefix(&header[..prefix_len], 0),
            Ok(None)
        );
    }
    let info = FramePrefix {
        kind: MessageKind::Response,
        correlation_id: CORRELATION,
        header_len: 12,
        payload_len: 128,
        frame_len: 140,
    };
    assert_eq!(MessageFrame::inspect_prefix(&header, 128), Ok(Some(info)));
    assert_eq!(
        MessageFrame::inspect_prefix(&header, 127),
        Err(FramePrefixError::PayloadLimitExceeded {
            payload_len: 128,
            max_payload_len: 127,
        })
    );
    assert_eq!(
        MessageFrame::from_bytes(&header),
        Err(WireError::UnexpectedEof)
    );
}

#[test]
fn opaque_payload_and_concatenation_preserve_existing_decoder_boundary() {
    let messages = [
        MessageFrame {
            format_version: 1,
            kind: MessageKind::Request,
            correlation_id: u64::MAX,
            payload: vec![255, 1, 3, 128, 0],
        },
        MessageFrame {
            format_version: 1,
            kind: MessageKind::Event,
            correlation_id: CORRELATION,
            payload: vec![],
        },
        MessageFrame {
            format_version: 1,
            kind: MessageKind::Response,
            correlation_id: 0,
            payload: vec![1; 128],
        },
    ];
    let stream: Vec<_> = messages.iter().flat_map(MessageFrame::to_bytes).collect();
    assert_eq!(
        MessageFrame::from_bytes(&stream),
        Err(WireError::TrailingBytes)
    );
    let mut rest = stream.as_slice();
    for message in messages {
        let info = MessageFrame::inspect_prefix(rest, message.payload.len() as u64)
            .unwrap()
            .unwrap();
        assert_eq!(info.kind, message.kind);
        assert_eq!(info.correlation_id, message.correlation_id);
        assert_eq!(info.payload_len, message.payload.len());
        assert_eq!(info.frame_len, message.to_bytes().len());
        assert_eq!(info.header_len + info.payload_len, info.frame_len);
        assert_eq!(&rest[info.header_len..info.frame_len], &message.payload);
        assert_eq!(
            MessageFrame::from_bytes(&rest[..info.frame_len]),
            Ok(message)
        );
        rest = &rest[info.frame_len..];
    }
    assert!(rest.is_empty());
}

#[test]
fn rejects_fixed_fields_as_soon_as_they_are_available() {
    for invalid in [0, 2, 255] {
        assert_eq!(
            MessageFrame::inspect_prefix(&[invalid], 0),
            Err(FramePrefixError::InvalidHeader(
                WireError::UnsupportedFrameVersion(invalid)
            ))
        );
    }
    assert_eq!(MessageFrame::inspect_prefix(&[1], 0), Ok(None));
    for invalid in 3..=255 {
        assert_eq!(
            MessageFrame::inspect_prefix(&[1, invalid], 0),
            Err(FramePrefixError::InvalidHeader(
                WireError::UnknownMessageKind(invalid)
            ))
        );
    }
}

#[test]
fn categorizes_every_tenth_byte_and_preserves_legacy_decoding() {
    let mut bytes = encode_header(2, CORRELATION, 0, 10);
    assert_eq!(MessageFrame::inspect_prefix(&bytes[..19], 0), Ok(None));
    for last in 0_u8..=255 {
        bytes[19] = last;
        let result = MessageFrame::inspect_prefix(&bytes, u64::MAX);
        let expected = match last {
            0 => Ok(Some(FramePrefix {
                kind: MessageKind::Event,
                correlation_id: CORRELATION,
                header_len: 20,
                payload_len: 0,
                frame_len: 20,
            })),
            1 => Err(FramePrefixError::FrameLengthOverflow {
                header_len: 20,
                payload_len: 1_u64 << 63,
            }),
            _ => Err(FramePrefixError::PayloadLengthOverflow),
        };
        assert_eq!(result, expected, "terminal byte {last}");
    }
    bytes[19] = 2;
    assert_eq!(MessageFrame::from_bytes(&bytes).unwrap().payload, []);
    assert_eq!(
        MessageFrame::inspect_prefix(&bytes, 0),
        Err(FramePrefixError::PayloadLengthOverflow)
    );
    bytes[19] = 128;
    bytes.push(0);
    assert_eq!(
        MessageFrame::inspect_prefix(&bytes, u64::MAX),
        Err(FramePrefixError::PayloadLengthOverflow)
    );
    assert_eq!(
        MessageFrame::from_bytes(&bytes),
        Err(WireError::OversizedVarint)
    );
}

#[test]
fn extent_and_cap_limits_inclusive_with_explicit_precedence() {
    let maximum = isize::MAX as u64;
    let header_len = encode_header(0, CORRELATION, maximum, 1).len();
    let payload_len = maximum - header_len as u64;
    let exact = encode_header(0, CORRELATION, payload_len, 1);
    assert_eq!(exact.len(), header_len);
    assert_eq!(
        MessageFrame::inspect_prefix(&exact, payload_len)
            .unwrap()
            .unwrap()
            .frame_len,
        isize::MAX as usize
    );
    assert_eq!(
        MessageFrame::inspect_prefix(&exact, payload_len - 1),
        Err(FramePrefixError::PayloadLimitExceeded {
            payload_len,
            max_payload_len: payload_len - 1,
        })
    );
    for unrepresentable in [payload_len + 1, usize::MAX as u64, u64::MAX] {
        let header = encode_header(0, CORRELATION, unrepresentable, 1);
        assert_eq!(
            MessageFrame::inspect_prefix(&header, 0),
            Err(FramePrefixError::FrameLengthOverflow {
                header_len: header.len(),
                payload_len: unrepresentable,
            })
        );
    }
}

#[test]
fn generated_prefixes_agree_with_widened_extent_oracle() {
    let mut state = 0x9040_ee48_f93b_762e_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let kinds = [
        MessageKind::Request,
        MessageKind::Response,
        MessageKind::Event,
    ];
    for _ in 0..4096 {
        let correlation = next();
        let kind = (next() % 3) as usize;
        let spread = (next() % 64) as u32;
        let payload = next() >> spread;
        let cap = match next() % 4 {
            0 => payload,
            1 => payload.saturating_sub(1),
            2 => next(),
            _ => next() % 4_096,
        };
        let header = encode_header(kind as u8, correlation, payload, 1 + (next() % 10) as usize);
        let total = u128::from(payload) + header.len() as u128;
        let expected = if total > isize::MAX as u128 {
            Err(FramePrefixError::FrameLengthOverflow {
                header_len: header.len(),
                payload_len: payload,
            })
        } else if payload > cap {
            Err(FramePrefixError::PayloadLimitExceeded {
                payload_len: payload,
                max_payload_len: cap,
            })
        } else {
            Ok(Some(FramePrefix {
                kind: kinds[kind],
                correlation_id: correlation,
                header_len: header.len(),
                payload_len: payload as usize,
                frame_len: total as usize,
            }))
        };
        let cut = (next() % header.len() as u64) as usize;
        assert_eq!(MessageFrame::inspect_prefix(&header[..cut], cap), Ok(None));
        assert_eq!(MessageFrame::inspect_prefix(&header, cap), expected);
        let mut suffix = header;
        suffix.extend([255; 31]);
        assert_eq!(MessageFrame::inspect_prefix(&suffix, cap), expected);
    }
}
