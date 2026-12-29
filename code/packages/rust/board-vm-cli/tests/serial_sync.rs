//! The serial path gets the line in step before its first request.
//!
//! An aborted session can leave the front of a frame in the board's decoder.
//! The next host's first frame is then glued to it and rejected. The cure is
//! `00` then HELLO with a fresh nonce (`board_vm_serial::sync`). Here a
//! pseudo-terminal stands in for the port and a thread for the board, its
//! decoder already holding half a frame. No hardware is touched.

#![cfg(unix)]

use std::io::{Cursor, Read, Write};

use board_vm_cli::{open_hardware_stream, run_repl, run_smoke, HardwareStream};
use board_vm_cli::{ReplOptions, SmokeOptions};
use board_vm_cli::{DEFAULT_INSTRUCTION_BUDGET, DEFAULT_PROGRAM_ID};
use board_vm_client::BoardVmClient;
use board_vm_loopback::LoopbackBoard;
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
use board_vm_serial::BoardSerialTransport;
use board_vm_session::DEFAULT_HOST_NONCE;
use serialport::{SerialPort, TTYPort};

/// The front of a frame somebody else never finished: no `00`.
const HALF_FRAME: [u8; 5] = [0x09, 0x42, 0x56, 0x4D, 0x01];

/// Start a board on the far end of a fresh pty; return the near end's path.
/// The near end is kept open so the path stays valid until the host opens it.
fn board_holding_half_a_frame() -> (String, TTYPort) {
    let (mut far, near) = TTYPort::pair().expect("open a pty");
    let path = near.name().expect("pty path");
    far.set_timeout(std::time::Duration::from_secs(60)).unwrap();
    std::thread::spawn(move || {
        let mut board = LoopbackBoard::<512, 8, 8>::new();
        let mut chunk = HALF_FRAME.to_vec();
        let mut byte = [0];
        while far.read_exact(&mut byte).is_ok() {
            if byte[0] != 0 {
                chunk.push(byte[0]);
                continue;
            }
            chunk.push(0);
            let (mut raw, mut payload, mut out) = ([0; 1024], [0; 512], [0; 1024]);
            // A chunk that is no frame is dropped, as a decoder does.
            let request = decode_wire_frame(&chunk, &mut raw);
            chunk.clear();
            let Ok(length) = request else { continue };
            let Ok(length) = board.handle_raw_frame(&raw[..length], &mut payload, &mut out) else {
                continue;
            };
            let mut wire = [0; 1100];
            let length = encode_wire_frame(&out[..length], &mut wire).unwrap();
            if far.write_all(&wire[..length]).is_err() {
                break;
            }
        }
    });
    (path, near)
}

/// macOS refuses a line speed on a pty; Linux takes 0 to mean "hang up".
const BAUD: u32 = if cfg!(target_os = "macos") {
    0
} else {
    115_200
};

fn repl_options(path: &str) -> ReplOptions {
    ReplOptions {
        port: Some(path.to_owned()),
        baud_rate: BAUD,
        endpoint: None,
        board: "auto".to_owned(),
        timeout_ms: 1_500,
        program_id: DEFAULT_PROGRAM_ID,
        instruction_budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
    }
}

#[test]
fn the_repl_first_command_succeeds_after_a_half_frame() {
    let (path, _near) = board_holding_half_a_frame();
    let mut output = Vec::new();
    run_repl(
        &repl_options(&path),
        Cursor::new("ping\nquit\n"),
        &mut output,
    )
    .expect("the session starts and pings");
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("hello board="), "{text}");
}

#[test]
fn the_smoke_run_succeeds_after_a_half_frame() {
    let (path, _near) = board_holding_half_a_frame();
    let options = SmokeOptions {
        port: Some(path),
        endpoint: None,
        board: "auto".to_owned(),
        baud_rate: BAUD,
        timeout_ms: 1_500,
        program_id: DEFAULT_PROGRAM_ID,
        instruction_budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
    };
    let report = run_smoke(&options).expect("every smoke stage answers");
    assert!(report.ping.ok);
}

/// The negative control, kept in the suite: the same board and the same
/// client on the bare stream, with nothing getting it in step, fails. So the
/// tests above pass because of the synchronisation and not by luck.
#[test]
fn without_getting_in_step_the_first_request_fails() {
    let (path, _near) = board_holding_half_a_frame();
    let (_, stream) = open_hardware_stream(&repl_options(&path)).unwrap();
    let HardwareStream::Serial(port) = stream else {
        panic!("a port path opens a serial stream");
    };
    let transport: BoardSerialTransport<_, 1024> = BoardSerialTransport::from_stream(port);
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(transport);
    assert!(client.hello(1).is_err());
}

#[test]
fn the_shared_transport_opener_refuses_the_simulator() {
    let options = board_vm_cli::ReplOptions {
        port: None,
        endpoint: Some("sim://".to_owned()),
        board: "auto".to_owned(),
        baud_rate: 115_200,
        timeout_ms: 100,
        program_id: 1,
        instruction_budget: 1,
        host_nonce: 0,
    };
    let refused = board_vm_cli::open_hardware_transport(&options)
        .err()
        .unwrap();
    assert!(refused.to_string().contains("sim://"), "{refused}");
    // The stream opener the session itself uses refuses it too.
    let refused = board_vm_cli::open_hardware_stream(&options).err().unwrap();
    assert!(refused.to_string().contains("sim://"), "{refused}");
}
