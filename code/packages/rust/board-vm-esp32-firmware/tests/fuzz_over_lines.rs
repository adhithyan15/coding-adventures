//! Random and damaged bytes, through the receive ring, into the server over
//! the shared backend and fake lines: no panic, and the server still answers
//! `HELLO` afterwards. Seeded, so a failure names the run that made it.

use std::cell::RefCell;

use board_vm_device::DeviceByteStream;
use board_vm_esp32::{DevKitV1, Esp32RxRing, Present};
use board_vm_esp32_firmware::{
    devkit_v1_server, esp32_endpoint, serve_esp32_available, ESP32_DEFAULT_BOARD_NONCE,
};
use board_vm_line_backend::fake::FakeLines;
use board_vm_line_backend::LineBackend;
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame, encode_hello, encode_wire_frame, Frame, Hello,
    MessageType, FLAG_RESPONSE_REQUIRED,
};

type All = LineBackend<FakeLines, DevKitV1, Present, Present, Present>;

/// What an image's stream will be: reads from the ring, writes to the wire.
struct RingStream<'a> {
    ring: &'a Esp32RxRing,
    /// Outside the endpoint, so the test can read it while the endpoint lives.
    written: &'a RefCell<Vec<u8>>,
}

impl DeviceByteStream for RingStream<'_> {
    type Error = ();

    fn read_byte(&mut self) -> Result<u8, ()> {
        self.ring.pop().ok_or(())
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, ()> {
        Ok(self.ring.pop())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.written.borrow_mut().extend_from_slice(bytes);
        Ok(())
    }
}

fn request(message_type: MessageType, payload: &[u8]) -> Vec<u8> {
    let mut raw = [0u8; 256];
    let raw_len = encode_frame(
        &Frame {
            flags: FLAG_RESPONSE_REQUIRED,
            message_type,
            request_id: 7,
            payload,
        },
        &mut raw,
    )
    .unwrap();
    let mut wire = [0u8; 300];
    let wire_len = encode_wire_frame(&raw[..raw_len], &mut wire).unwrap();
    wire[..wire_len].to_vec()
}

fn hello() -> Vec<u8> {
    let mut payload = [0u8; 64];
    let len = encode_hello(
        &Hello {
            min_version: 1,
            max_version: 1,
            host_name: "fuzz",
            host_nonce: 9,
        },
        &mut payload,
    )
    .unwrap();
    request(MessageType::HELLO, &payload[..len])
}

#[test]
fn damaged_bytes_never_stop_the_server_answering() {
    let requests = [hello(), request(MessageType::CAPS_QUERY, &[])];
    let mut losses = 0;
    for seed in 1..=400u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let ring = Esp32RxRing::new();
        let written = RefCell::new(Vec::new());
        let mut endpoint = esp32_endpoint(RingStream {
            ring: &ring,
            written: &written,
        });
        let mut device = devkit_v1_server(All::new(FakeLines::new()), ESP32_DEFAULT_BOARD_NONCE);

        for _ in 0..30 {
            let mut bytes = match next(4) {
                0 => (0..next(1_500)).map(|_| next(256) as u8).collect(),
                // Long enough, now and then, to overflow the ring.
                1 => vec![1 + next(200) as u8; next(6_000)],
                _ => requests[next(requests.len())].clone(),
            };
            for _ in 0..next(4) {
                if !bytes.is_empty() {
                    let at = next(bytes.len());
                    match next(3) {
                        0 => bytes[at] ^= 1 << next(8),
                        1 => drop(bytes.remove(at)),
                        _ => bytes.insert(at, next(256) as u8),
                    }
                }
            }
            for byte in bytes {
                ring.push(byte);
            }
            if next(20) == 0 {
                ring.overrun();
            }
            // Errors are expected here; a panic is not.
            for _ in 0..next(8) {
                let _ = serve_esp32_available(&mut endpoint, &mut device);
            }
        }
        losses += ring.losses();

        // Drain, end whatever is half received, and ask again.
        let drain = |endpoint: &mut _, device: &mut _| {
            for _ in 0..10_000 {
                let _ = serve_esp32_available(endpoint, device);
            }
        };
        drain(&mut endpoint, &mut device);
        ring.push(0);
        drain(&mut endpoint, &mut device);
        ring.push(0);
        drain(&mut endpoint, &mut device);
        let before = written.borrow().len();
        for byte in hello() {
            ring.push(byte);
        }
        drain(&mut endpoint, &mut device);
        let written = written.borrow();
        let mut raw = [0u8; 512];
        let len = decode_wire_frame(&written[before..], &mut raw)
            .unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        let frame = decode_frame(&raw[..len]).unwrap();
        assert_eq!(frame.message_type, MessageType::HELLO_ACK, "seed {seed}");
    }
    assert!(losses > 0, "the run must have exercised resynchronisation");
}
