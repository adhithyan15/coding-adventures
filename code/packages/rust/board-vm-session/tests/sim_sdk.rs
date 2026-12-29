//! The door the Python and Ruby extensions use: wire frames into the virtual
//! board, and a sensor read through the Rust drivers.

use board_vm_drivers::ErrorKind;
use board_vm_host::HostSession;
use board_vm_host::{write_blink_module, BlinkProgram};
use board_vm_protocol::{
    decode_frame, decode_run_report_header, decode_wire_frame, encode_wire_frame, MessageType,
    RunStatus, RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
};
use board_vm_session::sim::{SimSession, MAX_ENDPOINT_BYTES};
use board_vm_session::transport::EventSource;

const BME280: &str =
    "sim://board uno-r4-wifi\ni2c 0 0x76 bme280 seed=7 temperature_centi_c=2400..2500";

fn wire(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0; raw.len() * 2 + 8];
    let len = encode_wire_frame(raw, &mut out).unwrap();
    out.truncate(len);
    out
}

fn answer(board: &mut SimSession, raw: &[u8]) -> (MessageType, u16) {
    let response = board.exchange(&wire(raw)).unwrap();
    let mut out = [0; 1024];
    let len = decode_wire_frame(&response, &mut out).unwrap();
    let frame = decode_frame(&out[..len]).unwrap();
    (frame.message_type, frame.request_id)
}

#[test]
fn a_wire_frame_is_answered_by_the_board_the_endpoint_names() {
    let mut board = SimSession::open("sim://").unwrap();
    assert_eq!(board.profile(), "esp32");
    assert!(board.label().contains("unqualified profile"));
    assert!(format!("{board:?}").contains("sim://esp32"));
    let (mut payload, mut frame) = ([0; 256], [0; 256]);
    let written = HostSession::new()
        .hello_frame("test", 7, &mut payload, &mut frame)
        .unwrap();
    assert_eq!(
        answer(&mut board, &frame[..written.len]),
        (MessageType::HELLO_ACK, written.request_id)
    );
    assert_eq!(board.board_id(), "esp32-devkit-v1");
    let uno = SimSession::open("sim://uno-r4-wifi").unwrap();
    assert!(uno.label().contains("mirrors a firmware"));
}

#[test]
fn a_frame_that_is_not_one_is_refused() {
    let mut board = SimSession::open("sim://").unwrap();
    assert!(board.exchange(&[5, 1, 0]).unwrap_err().contains("stuffing"));
    assert!(board.exchange(&[1; 1025]).unwrap_err().contains("1024"));
    // Stuffed correctly, but not a frame: a board says nothing to it, or
    // says it is an error. Either way the call returns.
    let _ = board.exchange(&wire(b"nonsense"));
}

#[test]
fn an_endpoint_is_bounded_text_and_never_a_path() {
    for (endpoint, part) in [
        ("uno-r4-wifi", "not a sim:// endpoint"),
        ("tcp://127.0.0.1:1", "not a sim:// endpoint"),
        ("sim:///etc/hosts", "takes a profile"),
        ("sim://./Cargo.toml", "takes a profile"),
        ("sim://board nowhere", "sim://:"),
    ] {
        let error = SimSession::open(endpoint).unwrap_err();
        assert!(error.contains(part), "{endpoint}: {error}");
    }
    let long = format!("sim://{}", "x".repeat(MAX_ENDPOINT_BYTES));
    let error = SimSession::open(&long).unwrap_err();
    assert!(error.contains("at most"), "{error}");
    assert!(error.len() < 200, "the input is not echoed");
}

#[test]
fn a_bme280_is_read_through_the_rust_driver() {
    let mut board = SimSession::open(BME280).unwrap();
    let reading = board.read_bme280(0, 0x76).unwrap();
    let temperature = reading.channel("temperature").unwrap();
    assert_eq!((temperature.unit, temperature.scale), ("degC", 100));
    assert!(
        (2400..=2500).contains(&temperature.value),
        "{temperature:?}"
    );
    assert!(reading.value("pressure").is_some());
    assert!(reading.value("humidity").is_some());
    // Nothing is kept: a second read claims the part again.
    assert!(board.read_bme280(0, 0x76).is_ok());
    // What the driver did to the board is collected like any other activity.
    assert!(board
        .take_events()
        .listed
        .iter()
        .any(|w| w.starts_with("sleep:")));
}

/// Send a request the host builds, and return the reply's type and payload.
fn ask(
    board: &mut SimSession,
    host: &mut HostSession,
    build: impl FnOnce(&mut HostSession, &mut [u8], &mut [u8]) -> usize,
) -> (MessageType, Vec<u8>) {
    let (mut payload, mut frame) = ([0; 512], [0; 512]);
    let len = build(host, &mut payload, &mut frame);
    let response = board.exchange(&wire(&frame[..len])).unwrap();
    let mut out = [0; 1024];
    let len = decode_wire_frame(&response, &mut out).unwrap();
    let frame = decode_frame(&out[..len]).unwrap();
    (frame.message_type, frame.payload.to_vec())
}

fn upload(board: &mut SimSession, host: &mut HostSession, module: &[u8]) {
    ask(board, host, |h, p, f| {
        h.program_begin_frame(1, module, p, f).unwrap().len
    });
    ask(board, host, |h, p, f| {
        h.program_chunk_frame(1, 0, module, p, f).unwrap().len
    });
    ask(board, host, |h, p, f| {
        h.program_end_frame(1, p, f).unwrap().len
    });
}

/// A background program holding pin 13 ends when the sensor is read, and
/// its pin is released.
#[test]
fn a_read_ends_a_background_run_and_releases_its_pin() {
    let mut board = SimSession::open(BME280).unwrap();
    let mut host = HostSession::new();
    let mut module = [0; 128];
    let len = write_blink_module(
        BlinkProgram {
            pin: 13,
            high_ms: 250,
            low_ms: 250,
            max_stack: 4,
        },
        &mut module,
    )
    .unwrap();
    upload(&mut board, &mut host, &module[..len]);
    ask(&mut board, &mut host, |h, p, f| {
        h.run_background_frame(1, 100, p, f).unwrap().len
    });
    ask(&mut board, &mut host, |h, _, f| {
        h.ping_frame(f).unwrap().len
    });
    let running = board.take_events().listed;
    assert!(
        running.iter().any(|w| w.starts_with("gpio_write:13")),
        "{running:?}"
    );

    board.read_bme280(0, 0x76).unwrap();
    let during = board.take_events().listed;
    assert!(during.contains(&"gpio_close:13".to_owned()), "{during:?}");
    for _ in 0..4 {
        ask(&mut board, &mut host, |h, _, f| {
            h.ping_frame(f).unwrap().len
        });
    }
    let after = board.take_events().listed;
    assert!(after.is_empty(), "the run ended: {after:?}");
}

/// The read keeps no handle: running its last module again, without a
/// reset, finds the bus closed and holds only its own handle.
#[test]
fn a_read_holds_no_handle_afterwards() {
    let mut board = SimSession::open(BME280).unwrap();
    board.read_bme280(0, 0x76).unwrap();
    let mut host = HostSession::new();
    let (kind, payload) = ask(&mut board, &mut host, |h, p, f| {
        h.run_frame(1, RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 10_000, 0, p, f)
            .unwrap()
            .len
    });
    assert_eq!(kind, MessageType::RUN_REPORT);
    let (report, _) = decode_run_report_header(&payload).unwrap();
    assert_eq!((report.status, report.open_handles), (RunStatus::Halted, 1));
}

#[test]
fn a_read_that_cannot_work_is_a_typed_error() {
    let kind = |endpoint: &str, bus, address| {
        SimSession::open(endpoint)
            .unwrap()
            .read_bme280(bus, address)
            .unwrap_err()
            .kind
    };
    // Nothing answers at the address.
    assert_eq!(kind("sim://uno-r4-wifi", 0, 0x76), ErrorKind::BoardRefused);
    assert_eq!(kind("sim://esp32", 0, 0x76), ErrorKind::UnsupportedBoard);
    assert_eq!(kind(BME280, 5, 0x76), ErrorKind::Config);
    assert_eq!(kind(BME280, 0, 0x90), ErrorKind::Config);
}

#[test]
fn a_scripted_fault_reaches_the_reader() {
    let text = format!("{BME280}\nfault i2c 0 0x76 nack count=forever");
    let error = SimSession::open(&text)
        .unwrap()
        .read_bme280(0, 0x76)
        .unwrap_err();
    assert!(error.board_code.is_some(), "{error}");
}
