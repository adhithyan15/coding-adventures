//! Scripted HELLO and CAPS witnesses for the public client and driver lookup.

use board_vm_client::{
    BoardVmClient, CapabilityRequirementError, ClientError, RawFrameTransport, TransportError,
};
use board_vm_protocol::{decode_frame, encode_frame, Frame, MessageType, ProtocolError};

const FIRST_BOARD: &[u8; 8] = b"boreal-a";
const SECOND_BOARD: &[u8; 8] = b"hollow-b";
const HOST_NONCE: u32 = 0x1234_5678;
const GPIO_WRITE: u16 = 0x0002;
const TIME_SLEEP: u16 = 0x0010;

// Rows use literal little-endian IDs and flags, and intentionally misleading names.
const CALLABLE_GPIO: &[u8] = b"\x02\x00\x01\x01\x80\x07display";
const CALLABLE_TIME: &[u8] = b"\x10\x00\x01\x01\x80\x07display";
const NONCALLABLE_GPIO: &[u8] = b"\x02\x00\x01\x02\x80\x07display";
const OTHER_GPIO_VERSION: &[u8] = b"\x02\x00\x02\x01\x00\x07display";
const CONFLICTING_GPIO: &[u8] = b"\x02\x00\x09\x02\x00\x07display";
const FOREIGN_FIRST: &[u8] = b"\xfe\xa1\x04\x02\x40\x05first";
const FOREIGN_SECOND: &[u8] = b"\xfe\xa1\x08\x00\x20\x06second";

const DISCOVERY_REQUESTS: [(MessageType, u16); 2] =
    [(MessageType::HELLO, 1), (MessageType::CAPS_QUERY, 2)];

struct DiscoveryTransport {
    hello: Vec<u8>,
    caps: Result<Vec<u8>, TransportError>,
    requests: Vec<(MessageType, u16)>,
}

impl RawFrameTransport for DiscoveryTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response: &mut [u8],
    ) -> Result<usize, TransportError> {
        let request = decode_frame(request).unwrap();
        let request_key = (request.message_type, request.request_id);
        assert_eq!(
            DISCOVERY_REQUESTS.get(self.requests.len()),
            Some(&request_key)
        );
        assert_eq!(request.flags, 0x01);
        self.requests.push(request_key);

        let (message_type, request_id, payload) = if request.message_type == MessageType::HELLO {
            (MessageType::HELLO_ACK, 1, self.hello.as_slice())
        } else {
            assert!(request.payload.is_empty());
            let payload = self.caps.as_deref().map_err(|error| *error)?;
            (MessageType::CAPS_REPORT, 2, payload)
        };

        encode_frame(
            &Frame {
                flags: 0x02,
                message_type,
                request_id,
                payload,
            },
            response,
        )
        .map_err(|_| TransportError::ResponseTooLarge)
    }
}

type Client = BoardVmClient<DiscoveryTransport, 128, 256, 256>;

fn connect(board: &[u8; 8], caps: Result<Vec<u8>, TransportError>) -> Client {
    let hello = [
        b"\x01\x08".as_slice(),
        board.as_slice(),
        b"\x07fixture\x78\x56\x34\x12\x09\x00\x00\x00\x80\x00",
    ]
    .concat();
    let mut client = BoardVmClient::new(DiscoveryTransport {
        hello,
        caps,
        requests: Vec::new(),
    });
    let ack = client.hello(HOST_NONCE).unwrap();
    assert_eq!(ack.board_name.as_bytes(), board);
    client
}

fn caps_payload(board: &[u8; 8], rows: &[&[u8]]) -> Vec<u8> {
    let count = u8::try_from(rows.len()).unwrap();
    assert!(count < 128);
    let mut payload = [
        b"\x08".as_slice(),
        board.as_slice(),
        b"\x07fixture\x80\x00\x00\x00\x08\x02\x00",
        &[count],
    ]
    .concat();
    for row in rows {
        payload.extend_from_slice(row);
    }
    payload
}

#[test]
fn selects_by_advertised_operation_on_two_invented_boards() {
    for (board, row, expected) in [
        (FIRST_BOARD, CALLABLE_GPIO, GPIO_WRITE),
        (SECOND_BOARD, CALLABLE_TIME, TIME_SLEEP),
    ] {
        let mut client = connect(
            board,
            Ok(caps_payload(board, &[FOREIGN_FIRST, row, FOREIGN_SECOND])),
        );
        let descriptor = client.query_caps().unwrap();
        assert_eq!(descriptor.board_id.as_bytes(), board);
        let selected = [GPIO_WRITE, TIME_SLEEP]
            .into_iter()
            .find_map(|id| descriptor.require_callable(id, 1).ok())
            .unwrap();
        assert_eq!(selected.id, expected);
        assert_eq!(selected.version, 1);
        assert_eq!(selected.flags, 0x8001);
        assert_eq!(selected.name, "display");

        let inventory: Vec<_> = descriptor
            .capabilities
            .iter()
            .map(|row| (row.id, row.version, row.flags, row.name.as_str()))
            .collect();
        assert_eq!(
            inventory,
            [
                (0xA1FE, 4, 0x4002, "first"),
                (expected, 1, 0x8001, "display"),
                (0xA1FE, 8, 0x2000, "second"),
            ]
        );
        assert_eq!(client.transport().requests, DISCOVERY_REQUESTS);
    }
}

#[test]
fn refuses_missing_duplicate_wrong_kind_and_wrong_version_operations() {
    use CapabilityRequirementError::{Ambiguous, Missing, NotCallable, VersionMismatch};

    let cases: &[(&[&[u8]], CapabilityRequirementError)] = &[
        (&[CALLABLE_TIME], Missing { id: GPIO_WRITE }),
        (
            &[CALLABLE_GPIO, CONFLICTING_GPIO],
            Ambiguous { id: GPIO_WRITE },
        ),
        (
            &[CONFLICTING_GPIO, CALLABLE_GPIO],
            Ambiguous { id: GPIO_WRITE },
        ),
        (
            &[NONCALLABLE_GPIO],
            NotCallable {
                id: GPIO_WRITE,
                flags: 0x8002,
            },
        ),
        (
            &[OTHER_GPIO_VERSION],
            VersionMismatch {
                id: GPIO_WRITE,
                expected: 1,
                actual: 2,
            },
        ),
    ];

    for (rows, expected) in cases {
        let mut client = connect(FIRST_BOARD, Ok(caps_payload(FIRST_BOARD, rows)));
        let descriptor = client.query_caps().unwrap();
        assert_eq!(descriptor.capabilities.len(), rows.len());
        assert_eq!(descriptor.require_callable(GPIO_WRITE, 1), Err(*expected));
        assert_eq!(client.transport().requests, DISCOVERY_REQUESTS);
    }
}

#[test]
fn failed_caps_exchange_returns_no_descriptor_and_sends_no_retry_or_upload() {
    let mut truncated = caps_payload(FIRST_BOARD, &[CALLABLE_GPIO]);
    truncated.pop();
    for (caps, expected) in [
        (
            Ok(truncated),
            ClientError::Protocol(ProtocolError::InputTooShort),
        ),
        (
            Err(TransportError::Io),
            ClientError::Transport(TransportError::Io),
        ),
    ] {
        let mut client = connect(FIRST_BOARD, caps);
        assert_eq!(client.query_caps(), Err(expected));
        assert_eq!(client.transport().requests, DISCOVERY_REQUESTS);
    }
}
