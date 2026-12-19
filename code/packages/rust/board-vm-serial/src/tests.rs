use super::*;
use std::collections::VecDeque;
use std::io;

use board_vm_protocol::{
    decode_wire_frame, encode_frame, encode_ping, encode_pong, encode_wire_frame, Frame,
    MessageType, Ping, Pong, FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};

#[derive(Default)]
struct ScriptedSerialStream {
    read: VecDeque<u8>,
    written: Vec<u8>,
}

impl ScriptedSerialStream {
    fn with_read(bytes: &[u8]) -> Self {
        Self {
            read: bytes.iter().copied().collect(),
            written: Vec::new(),
        }
    }
}

impl Read for ScriptedSerialStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.read.is_empty() {
            return Ok(0);
        }
        let len = out.len().min(2).min(self.read.len());
        for slot in out.iter_mut().take(len) {
            *slot = self.read.pop_front().unwrap();
        }
        Ok(len)
    }
}

impl Write for ScriptedSerialStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn raw_frame(flags: u8, message_type: MessageType, request_id: u16, payload: &[u8]) -> Vec<u8> {
    let mut raw = [0; 64];
    let len = encode_frame(
        &Frame {
            flags,
            message_type,
            request_id,
            payload,
        },
        &mut raw,
    )
    .unwrap();
    raw[..len].to_vec()
}

fn raw_ping(request_id: u16, nonce: u32) -> Vec<u8> {
    let mut payload = [0; 8];
    let payload_len = encode_ping(&Ping { nonce }, &mut payload).unwrap();
    raw_frame(
        FLAG_RESPONSE_REQUIRED,
        MessageType::PING,
        request_id,
        &payload[..payload_len],
    )
}

fn raw_pong(request_id: u16, nonce: u32) -> Vec<u8> {
    let mut payload = [0; 8];
    let payload_len = encode_pong(&Pong { nonce }, &mut payload).unwrap();
    raw_frame(
        FLAG_IS_RESPONSE,
        MessageType::PONG,
        request_id,
        &payload[..payload_len],
    )
}

fn wire_frame(raw: &[u8]) -> Vec<u8> {
    let mut wire = [0; 96];
    let len = encode_wire_frame(raw, &mut wire).unwrap();
    wire[..len].to_vec()
}

#[test]
fn default_config_matches_usb_serial_smoke_test_defaults() {
    let config = SerialConfig::new("/dev/ttyACM0");

    assert_eq!(config.path, "/dev/ttyACM0");
    assert_eq!(config.baud_rate, 115_200);
    assert_eq!(config.timeout, Duration::from_millis(1_000));
    assert_eq!(config.data_bits, DataBits::Eight);
    assert_eq!(config.flow_control, FlowControl::None);
    assert_eq!(config.parity, Parity::None);
    assert_eq!(config.stop_bits, StopBits::One);
    assert_eq!(config.dtr_on_open, None);
    assert!(!config.clear_on_open);
    assert_eq!(config.settle_on_open, Duration::ZERO);
}

#[test]
fn config_builder_sets_serial_options() {
    let config = SerialConfig::new("COM7")
        .baud_rate(230_400)
        .timeout(Duration::from_millis(250))
        .data_bits(DataBits::Seven)
        .flow_control(FlowControl::Software)
        .parity(Parity::Even)
        .stop_bits(StopBits::Two)
        .dtr_on_open(true)
        .clear_on_open(true)
        .settle_on_open(Duration::from_millis(50));

    assert_eq!(config.path, "COM7");
    assert_eq!(config.baud_rate, 230_400);
    assert_eq!(config.timeout, Duration::from_millis(250));
    assert_eq!(config.data_bits, DataBits::Seven);
    assert_eq!(config.flow_control, FlowControl::Software);
    assert_eq!(config.parity, Parity::Even);
    assert_eq!(config.stop_bits, StopBits::Two);
    assert_eq!(config.dtr_on_open, Some(true));
    assert!(config.clear_on_open);
    assert_eq!(config.settle_on_open, Duration::from_millis(50));
}

#[test]
fn config_builder_can_preserve_dtr_after_override() {
    let config = SerialConfig::new("COM7")
        .dtr_on_open(true)
        .preserve_dtr_on_open();

    assert_eq!(config.dtr_on_open, None);
}

#[test]
fn arduino_bootloader_touch_uses_the_reset_baud_rate() {
    assert_eq!(ARDUINO_BOOTLOADER_TOUCH_BAUD_RATE, 1_200);
    assert_eq!(ARDUINO_BOOTLOADER_TOUCH_TIMEOUT_MS, 250);
    assert_eq!(ARDUINO_BOOTLOADER_TOUCH_DTR_HIGH_MS, 50);
    assert_eq!(ARDUINO_BOOTLOADER_TOUCH_SETTLE_MS, 1_500);
}

#[test]
fn exchanges_raw_frames_over_serial_byte_stream() {
    let request = raw_ping(9, 0xDEAD_BEEF);
    let response = raw_pong(9, 0xDEAD_BEEF);
    let stream = ScriptedSerialStream::with_read(&wire_frame(&response));
    let mut transport: BoardSerialTransport<_, 96> = BoardSerialTransport::from_stream(stream);
    let mut response_out = [0; 64];

    let response_len = transport
        .exchange_raw_frame_checked(&request, &mut response_out)
        .unwrap();
    assert_eq!(&response_out[..response_len], &response);

    let stream = transport.into_inner().into_inner();
    let mut decoded_request = [0; 64];
    let request_len = decode_wire_frame(&stream.written, &mut decoded_request).unwrap();
    assert_eq!(&decoded_request[..request_len], &request);
}
