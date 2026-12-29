pub(crate) mod fake_port;

use super::*;
use fake_port::FakeSerial;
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

#[test]
fn a_transport_receives_and_lends_its_stream() {
    let response = raw_pong(3, 7);
    let stream = ScriptedSerialStream::with_read(&wire_frame(&response));
    let mut transport: BoardSerialTransport<_, 96> = BoardSerialTransport::from_stream(stream);
    let mut out = [0; 64];
    let length = transport.receive_raw_frame(&mut out).unwrap();
    assert_eq!(&out[..length], &response);
    let _: &StreamTransport<_, 96> = transport.stream_transport();

    // The stream has ended: a second receive is an error, not a hang.
    assert!(matches!(
        transport.receive_raw_frame(&mut out),
        Err(SerialTransportError::Stream(_))
    ));
}

#[test]
fn a_transport_is_a_raw_frame_transport() {
    let request = raw_ping(4, 11);
    let response = raw_pong(4, 11);
    let stream = ScriptedSerialStream::with_read(&wire_frame(&response));
    let mut transport: BoardSerialTransport<_, 96> = BoardSerialTransport::from_stream(stream);
    let mut out = [0; 64];
    let length = RawFrameTransport::exchange_raw_frame(&mut transport, &request, &mut out).unwrap();
    assert_eq!(&out[..length], &response);
}

type Opened = Result<BoardSerialTransport<Box<dyn SerialPort>>, SerialTransportError>;

/// Open `config` over `fake`, returning what was asked of the builder and the
/// pauses taken.
fn open_fake(
    config: &SerialConfig,
    fake: &FakeSerial,
) -> (Opened, Option<SerialPortBuilder>, Vec<Duration>) {
    let mut built = None;
    let mut pauses = Vec::new();
    let opened = BoardSerialTransport::open_with(
        config,
        |builder, timeout| {
            assert_eq!(timeout, config.timeout);
            built = Some(builder);
            Ok(fake.boxed())
        },
        |pause| pauses.push(pause),
    );
    (opened, built, pauses)
}

#[test]
fn opening_applies_the_configuration_and_clears_either_side_of_the_settle() {
    let fake = FakeSerial::default();
    let config = SerialConfig::new("fake")
        .dtr_on_open(true)
        .clear_on_open(true)
        .settle_on_open(Duration::from_millis(7));
    let (opened, built, pauses) = open_fake(&config, &fake);
    assert!(opened.is_ok());
    assert_eq!(pauses, [Duration::from_millis(7)]);
    assert_eq!(fake.calls("clear"), 2);
    let expected = serialport::new("fake", DEFAULT_BAUD_RATE)
        .timeout(config.timeout)
        .data_bits(DataBits::Eight)
        .flow_control(FlowControl::None)
        .parity(Parity::None)
        .stop_bits(StopBits::One)
        .dtr_on_open(true);
    assert_eq!(built, Some(expected));

    // Without the options: no clear, no pause.
    let fake = FakeSerial::default();
    let (opened, _, pauses) = open_fake(&SerialConfig::new("fake"), &fake);
    assert!(opened.is_ok());
    assert!(pauses.is_empty());
    assert_eq!(fake.calls("clear"), 0);

    // A settle alone pauses and clears nothing.
    let fake = FakeSerial::default();
    let config = SerialConfig::new("fake").settle_on_open(Duration::from_millis(3));
    let (opened, _, pauses) = open_fake(&config, &fake);
    assert!(opened.is_ok());
    assert_eq!(pauses, [Duration::from_millis(3)]);
    assert_eq!(fake.calls("clear"), 0);
}

#[test]
fn a_clear_that_fails_while_opening_is_a_configure_error() {
    let config = SerialConfig::new("fake")
        .clear_on_open(true)
        .settle_on_open(Duration::from_millis(1));
    for which in [1, 2] {
        let fake = FakeSerial::failing("clear", which);
        let (opened, _, pauses) = open_fake(&config, &fake);
        assert!(matches!(opened, Err(SerialTransportError::Configure(_))));
        assert_eq!(fake.calls("clear"), which);
        assert_eq!(pauses.len(), which - 1);
        assert_eq!(fake.calls("drop"), 1, "the port is closed again");
    }
}

#[test]
fn a_port_that_does_not_exist_is_an_open_error() {
    let missing = "/nonexistent/board-vm-port";
    let opened = BoardSerialTransport::<_, 1024>::open(&SerialConfig::new(missing));
    assert!(matches!(opened, Err(SerialTransportError::Open(_))));
    // The bootloader touch, with its default and explicit timings.
    assert!(touch_arduino_bootloader(missing).is_err());
    assert!(touch_arduino_bootloader_with_timing(missing, Duration::ZERO, Duration::ZERO).is_err());
}

fn touch(fake: &FakeSerial, settle: Duration) -> (bool, Vec<Duration>) {
    let mut pauses = Vec::new();
    let touched = touch_with(
        serialport::new("fake", ARDUINO_BOOTLOADER_TOUCH_BAUD_RATE),
        settle,
        |_| Ok(fake.boxed()),
        |pause| pauses.push(pause),
    );
    (touched.is_ok(), pauses)
}

#[test]
fn a_bootloader_touch_drops_dtr_after_holding_it_then_settles() {
    let hold = Duration::from_millis(ARDUINO_BOOTLOADER_TOUCH_DTR_HIGH_MS);
    let settle = Duration::from_millis(9);
    let fake = FakeSerial::default();
    assert_eq!(touch(&fake, settle), (true, vec![hold, settle]));
    assert_eq!(fake.log(), ["dtr true", "dtr false", "drop"]);

    let fake = FakeSerial::default();
    assert_eq!(touch(&fake, Duration::ZERO), (true, vec![hold]));
}

#[test]
fn a_bootloader_touch_stops_at_the_first_failure() {
    let fake = FakeSerial::failing("dtr", 1);
    assert_eq!(touch(&fake, Duration::from_millis(9)), (false, vec![]));
    assert_eq!(fake.log(), ["dtr true", "drop"]);

    let fake = FakeSerial::failing("dtr", 2);
    let (touched, pauses) = touch(&fake, Duration::from_millis(9));
    assert!(!touched);
    assert_eq!(pauses.len(), 1, "no settle after a failed touch");

    let refused = touch_with(
        serialport::new("fake", ARDUINO_BOOTLOADER_TOUCH_BAUD_RATE),
        Duration::ZERO,
        |_| {
            Err(serialport::Error::new(
                serialport::ErrorKind::NoDevice,
                "gone",
            ))
        },
        |_| panic!("nothing to wait for"),
    );
    assert_eq!(refused.unwrap_err().kind(), serialport::ErrorKind::NoDevice);
}
