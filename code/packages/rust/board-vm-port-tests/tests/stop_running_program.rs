//! Stopping a running program, port by port (issue #24182).
//!
//! **These tests assert today's defective behaviour on purpose** (not
//! `#[ignore]`d), so `cargo test` passes now, runs them every time, and fails
//! when the behaviour changes.  Whoever fixes #24182 flips the assertions.
//!
//! ## The two ways to run, and what can interrupt each
//!
//! ```text
//!   foreground RUN   board: [ run ..................... ] then read the wire
//!                    host:  blocked waiting for the report
//!
//!   background RUN   board: [slice] report, then: read wire? -> serve
//!                                                  idle?     -> poll_background
//!                                                             (only if the
//!                                                              loop calls it)
//! ```
//!
//! The firmware loops reproduced below:
//!
//! | loop | serves with | calls `poll_background` |
//! |---|---|---|
//! | Uno R4 SerialUSB (`uno_r4_wifi_serialusb_server.rs`) | `serve_serial_usb_available` | yes, when idle |
//! | Uno R4 UART (`uno_r4_wifi_uart_server.rs`) | `serve_one` | no |
//! | ESP32 / Pico firmware crates (libraries, no `main`) | `serve_*_available` | no |
//! | bench live loop (`esp32-bench/firmware/src/lib.rs`) | `serve_available` | no |
//! | TCP server (`board-vm-tcp-server`) | `serve_available` | yes, every poll |
//! | loopback / `sim://` board | one `run_module` per RUN | has no such thing |

mod support;

use board_vm_client::{BoardVmClient, ClientError};
use board_vm_device::{
    DeviceStreamEndpoint, DeviceStreamPoll, DEFAULT_BACKGROUND_INSTRUCTION_SLICE,
};
use board_vm_host::{write_blink_module, BlinkProgram, HostSession, BLINK_MODULE_LEN};
use board_vm_protocol::{
    decode_frame, decode_run_report_header, decode_wire_frame, MessageType, RunStatus,
    RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use support::{Chip, Link, Shared, Wire};

/// `JUMP_S8 -2`: jumps to itself for ever and touches nothing.
///
/// ```text
///   header: "BVM1" 1 0 max_stack=1 0 | code_len=2 | 30 FE | const_len=0
/// ```
const SPIN: [u8; 12] = [b'B', b'V', b'M', b'1', 1, 0, 1, 0, 2, 0x30, 0xFE, 0];

/// `PUSH_U16 1; CALL time.sleep_ms; JUMP_S8 -8`: sleeps one millisecond per
/// lap for ever.  The chip's clock advances with each sleep.
const SLEEPY: [u8; 18] = [
    b'B', b'V', b'M', b'1', 1, 0, 1, 0, 8, // header, 8 code bytes
    0x13, 1, 0, // PUSH_U16 1
    0x41, 0x10, 0x00, // CALL_U16 time.sleep_ms
    0x30, 0xF8, // JUMP_S8 -8
    0,
];

type Serve = Box<dyn FnMut() -> Result<(), String>>;
type Client = BoardVmClient<Link<Serve>, 512, 768, 768>;

/// An ESP32 DevKit served the way the firmware crate offers it.
fn esp32(world: &Shared) -> Client {
    let mut device = board_vm_esp32::devkit_v1_device(Chip(world.clone()), 1);
    let mut endpoint = board_vm_esp32_firmware::esp32_endpoint(Wire(world.clone()));
    let serve: Serve = Box::new(move || {
        board_vm_esp32_firmware::serve_esp32_available(&mut endpoint, &mut device)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    });
    BoardVmClient::new(Link::new(world.clone(), serve))
}

fn blink() -> [u8; BLINK_MODULE_LEN] {
    let mut module = [0; BLINK_MODULE_LEN];
    write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
    module
}

const FOREGROUND: u8 = RUN_FLAG_RESET_VM_BEFORE_RUN;

// ---------------------------------------------------------------- foreground

/// (a) A never-ending loop in the foreground *does* return: at the first check
/// point at or past the budget.  The budget is whatever the host asks; no
/// serial port caps it (only the TCP server does, at 100,000).
#[test]
fn a_foreground_run_of_an_endless_loop_returns_at_the_instruction_budget() {
    let world = Shared::default();
    let mut client = esp32(&world);
    client.upload_program(1, &SPIN).unwrap();
    // 12 is the CLI's, Python's and Ruby's default budget; 1000 is
    // `board-vm-host`'s; 1_000_000 shows nothing caps a larger one.
    for budget in [12, 1000, 1_000_000] {
        let report = client.run(1, FOREGROUND, budget, 0).unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(report.instructions_executed, budget);
    }
}

/// The host cannot "continue": every foreground RUN starts again at
/// instruction 0 with a fresh cursor.  Two runs of 30 count 30 each, not 60.
///
/// A foreground run that ends at its budget keeps nothing: BVM22 step 1 made it
/// release everything, so the report has no open handle, the chip's pin has
/// been returned to the safe state, and a further run (with or without the
/// reset flag) opens the pin afresh instead of piling a second handle on it.
#[test]
fn a_budget_exceeded_foreground_run_cannot_be_resumed() {
    let world = Shared::default();
    let mut client = esp32(&world);
    client.upload_program(1, &blink()).unwrap();
    let first = client.run(1, FOREGROUND, 30, 0).unwrap();
    let writes = world.borrow().pin_writes;
    let second = client.run(1, FOREGROUND, 30, 0).unwrap();
    assert_eq!(first.instructions_executed, second.instructions_executed);
    assert_eq!(world.borrow().pin_writes, writes * 2);

    // Without the reset the program still starts over; there is no handle
    // from the previous run for it to meet.
    let again = client.run(1, 0, 30, 0).unwrap();
    assert_eq!(again.instructions_executed, first.instructions_executed);
    assert_eq!(
        (first.open_handles, second.open_handles, again.open_handles),
        (0, 0, 0)
    );
    assert_eq!(world.borrow().pin_releases, 3, "one release per run");
}

/// (b) `time_budget_ms` is carried on the wire and read by nobody: a 1 ms
/// limit lets a sleeping loop run for 333 ms of board time, exactly as 0 does.
#[test]
fn defect_24182_time_budget_ms_is_ignored() {
    let run = |time_budget_ms| {
        let world = Shared::default();
        let mut client = esp32(&world);
        client.upload_program(1, &SLEEPY).unwrap();
        client.run(1, FOREGROUND, 1000, time_budget_ms).unwrap()
    };
    let limited = run(1);
    assert_eq!(limited, run(0));
    assert_eq!(limited.status, RunStatus::BudgetExceeded);
    // The budget is rounded up to the end of the three-instruction lap.
    assert!((1000..1003).contains(&limited.instructions_executed));
    assert!(limited.elapsed_ms > 300, "{}", limited.elapsed_ms);
}

/// With the largest budget there is, the run is still going after ten thousand
/// sleeps.  Only the test's injected pin fault ends it; on a board, only reset
/// or power would (or waiting out 2^32 instructions).
#[test]
fn defect_24182_the_largest_budget_keeps_the_board_away_indefinitely() {
    let world = Shared::default();
    let mut client = esp32(&world);
    client.upload_program(1, &SLEEPY).unwrap();
    world.borrow_mut().fail_at_sleep = Some(10_000);
    let result = client.run(1, FOREGROUND, u32::MAX, 1);
    assert!(matches!(result, Err(ClientError::Board(_))), "{result:?}");
    assert_eq!(world.borrow().sleeps, 10_000);
}

/// (a) A STOP sent while a foreground run is executing is not read until the
/// run is over.  (`BoardVmClient` cannot even send one: `run` holds `&mut self`
/// until the report arrives.  So the bytes are injected from inside the run.)
#[test]
fn defect_24182_stop_during_a_foreground_run_waits_for_the_run_to_end() {
    let world = Shared::default();
    let mut device = board_vm_esp32::devkit_v1_device(Chip(world.clone()), 1);
    let mut endpoint = board_vm_esp32_firmware::esp32_endpoint(Wire(world.clone()));
    let mut session = HostSession::new();
    let (mut payload, mut raw) = ([0; 512], [0; 768]);
    let mut link = Link::new(world.clone(), || Ok::<(), String>(()));
    let mut serve = || {
        board_vm_esp32_firmware::serve_esp32_available(&mut endpoint, &mut device).unwrap();
        let mut reply = [0; 768];
        let wire = std::mem::take(&mut world.borrow_mut().tx);
        let n = decode_wire_frame(&wire, &mut reply).unwrap();
        let frame = decode_frame(&reply[..n]).unwrap();
        let status = (frame.message_type == MessageType::RUN_REPORT)
            .then(|| decode_run_report_header(frame.payload).unwrap().0.status);
        (frame.message_type, status)
    };

    let f = session
        .program_begin_frame(1, &SLEEPY, &mut payload, &mut raw)
        .unwrap();
    link.send(&raw[..f.len]);
    serve();
    let f = session
        .program_chunk_frame(1, 0, &SLEEPY, &mut payload, &mut raw)
        .unwrap();
    link.send(&raw[..f.len]);
    serve();
    let f = session
        .program_end_frame(1, &mut payload, &mut raw)
        .unwrap();
    link.send(&raw[..f.len]);
    serve();

    let run = session
        .run_frame(1, FOREGROUND, 3000, 0, &mut payload, &mut raw)
        .unwrap();
    link.send(&raw[..run.len]);
    let stop = session.stop_frame(&mut raw).unwrap();
    let mut stop_wire = [0; 64];
    let n = board_vm_protocol::encode_wire_frame(&raw[..stop.len], &mut stop_wire).unwrap();
    world.borrow_mut().send_on_first_sleep = stop_wire[..n].to_vec();

    let (kind, status) = serve();
    assert_eq!(kind, MessageType::RUN_REPORT);
    assert_eq!(status, Some(RunStatus::BudgetExceeded), "not Stopped");
    {
        let world = world.borrow();
        assert_eq!(world.sleeps, 1000, "all of the run happened");
        assert_eq!(world.rx.len(), n, "STOP is still unread");
    }
    assert_eq!(
        serve().1,
        Some(RunStatus::Stopped),
        "served only afterwards"
    );
}

// ---------------------------------------------------------------- background

/// Start blink in the background, run `idle` turns of the firmware loop with a
/// silent host, then STOP.  Returns pin writes (at start, after idling, after
/// STOP and idling again) and the status STOP reports.
fn background_then_stop(client: &mut Client, world: &Shared, idle: usize) -> ([u32; 3], RunStatus) {
    client.upload_program(1, &blink()).unwrap();
    let report = client.run_background(1, 1000).unwrap();
    assert_eq!(report.status, RunStatus::Running);
    let at_start = world.borrow().pin_writes;
    for _ in 0..idle {
        (client.transport_mut().serve)().unwrap();
    }
    let after_idle = world.borrow().pin_writes;
    let stop = client.stop().unwrap();
    for _ in 0..idle {
        (client.transport_mut().serve)().unwrap();
    }
    (
        [at_start, after_idle, world.borrow().pin_writes],
        stop.status,
    )
}

/// (c) ESP32 firmware helper: one slice, then nothing.  `run_background`
/// reports `Running`, the LED is written once and stays that way.  STOP is
/// received, so what is broken here is running, not stopping.
#[test]
fn defect_24182_esp32_background_run_stalls_after_one_slice() {
    let world = Shared::default();
    let mut client = esp32(&world);
    let (writes, stopped) = background_then_stop(&mut client, &world, 100);
    assert_eq!(writes, [1, 1, 1]);
    assert_eq!(stopped, RunStatus::Stopped);
}

/// (c) The same for the Pico firmware helper.
#[test]
fn defect_24182_pico_background_run_stalls_after_one_slice() {
    let world = Shared::default();
    let mut device = board_vm_pico::pico_device(Chip(world.clone()), 1);
    let mut endpoint = board_vm_pico_firmware::pico_endpoint(Wire(world.clone()));
    let serve: Serve = Box::new(move || {
        board_vm_pico_firmware::serve_pico_available(&mut endpoint, &mut device)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    });
    let mut client = BoardVmClient::new(Link::new(world.clone(), serve));
    let (writes, stopped) = background_then_stop(&mut client, &world, 100);
    assert_eq!(writes, [1, 1, 1]);
    assert_eq!(stopped, RunStatus::Stopped);
}

/// (c) The shape of the bench's `bench_live_poll` on every board it builds for:
/// `serve_available` and nothing else.  (The bench crate is its own workspace
/// with C hooks, so its body is reproduced here rather than linked.)
#[test]
fn defect_24182_bench_live_loop_shape_stalls_after_one_slice() {
    let world = Shared::default();
    let mut device = board_vm_uno_r4::wifi_device(Chip(world.clone()), 1);
    let mut endpoint: DeviceStreamEndpoint<Wire> = DeviceStreamEndpoint::new(Wire(world.clone()));
    let serve: Serve = Box::new(move || {
        endpoint
            .serve_available(&mut device)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    });
    let mut client = BoardVmClient::new(Link::new(world.clone(), serve));
    let (writes, stopped) = background_then_stop(&mut client, &world, 100);
    assert_eq!(writes, [1, 1, 1]);
    assert_eq!(stopped, RunStatus::Stopped);
}

/// (c) The Uno R4 UART server blocks in `serve_one`: with a silent host it is
/// stuck reading, so the run stays at its first slice.  A blocking read cannot
/// be "idled" on a fake, so there are no idle turns here.
#[test]
fn defect_24182_uno_r4_uart_background_run_stalls_after_one_slice() {
    let world = Shared::default();
    let mut device = board_vm_uno_r4::wifi_device(Chip(world.clone()), 1);
    let mut endpoint: DeviceStreamEndpoint<Wire, 1024, 512, 256> =
        DeviceStreamEndpoint::new(Wire(world.clone()));
    let serve: Serve = Box::new(move || {
        endpoint
            .serve_one(&mut device)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    });
    let mut client = BoardVmClient::new(Link::new(world.clone(), serve));
    let (writes, stopped) = background_then_stop(&mut client, &world, 0);
    assert_eq!(writes, [1, 1, 1]);
    assert_eq!(stopped, RunStatus::Stopped);
}

/// The one serial loop that works: Uno R4 SerialUSB, whose body is reproduced
/// from `uno_r4_wifi_serialusb_server.rs` (the binary itself is ARM only).
/// The program advances while the host is silent and STOP ends it.
#[test]
fn uno_r4_serial_usb_background_run_advances_and_stops() {
    let world = Shared::default();
    let mut device = board_vm_uno_r4::wifi_device(Chip(world.clone()), 1);
    let mut endpoint =
        board_vm_uno_r4_firmware::serial_usb_server::serial_usb_endpoint(Wire(world.clone()));
    let serve: Serve = Box::new(move || {
        match board_vm_uno_r4_firmware::serial_usb_server::serve_serial_usb_available(
            &mut endpoint,
            &mut device,
        ) {
            Ok(DeviceStreamPoll::Served(_)) => Ok(()),
            Ok(DeviceStreamPoll::Idle) => device
                .poll_background(DEFAULT_BACKGROUND_INSTRUCTION_SLICE)
                .map(|_| ())
                .map_err(|e| format!("{e:?}")),
            Err(e) => Err(format!("{e:?}")),
        }
    });
    let mut client = BoardVmClient::new(Link::new(world.clone(), serve));
    let ([at_start, after_idle, after_stop], stopped) =
        background_then_stop(&mut client, &world, 100);
    assert!(after_idle > at_start + 10, "{at_start} -> {after_idle}");
    assert_eq!(after_stop, after_idle, "nothing runs after STOP");
    assert_eq!(stopped, RunStatus::Stopped);
}

/// The TCP server advances a background run on every poll and stops it.
#[test]
fn tcp_server_background_run_advances_and_stops() {
    use board_vm_tcp_server::{OwnedBoardVmTcpServer, TcpServerConfig};
    use std::{cell::RefCell, rc::Rc};

    // The server wants a factory that owns its world for `'static`.
    let world = Shared::default();
    let chip_world = world.clone();
    let server: OwnedBoardVmTcpServer<'static, _, _> = OwnedBoardVmTcpServer::bind_owned(
        "127.0.0.1:0".parse().unwrap(),
        TcpServerConfig::new(),
        board_vm_device::DeviceDescriptor::blink_mvp("tcp-board", 1),
        move || board_vm_esp32::Esp32Board::devkit_v1(Chip(chip_world.clone())),
    )
    .unwrap();
    let host = support::tcp_transport(server, Rc::new(RefCell::new(None)));
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(host);
    client.upload_program(1, &blink()).unwrap();
    client.run_background(1, 1000).unwrap();
    let at_start = world.borrow().pin_writes;
    for _ in 0..100 {
        client.transport_mut().server.poll().unwrap();
    }
    let after_idle = world.borrow().pin_writes;
    assert!(after_idle > at_start + 10, "{at_start} -> {after_idle}");
    assert_eq!(client.stop().unwrap().status, RunStatus::Stopped);
    let stopped_at = world.borrow().pin_writes;
    for _ in 0..100 {
        client.transport_mut().server.poll().unwrap();
    }
    assert_eq!(world.borrow().pin_writes, stopped_at);
}

/// The loopback board (tests, browser demo, `sim://`) runs one budget's worth
/// inside the RUN, answers `Running`, and never runs any more.  So the
/// simulator cannot show whether a board would advance or stop a program.
#[test]
fn defect_24182_loopback_background_run_never_advances() {
    let mut board = board_vm_loopback::LoopbackBoard::<512, 8, 8>::new();
    let mut scratch = [0; 512];
    let mut session = HostSession::new();
    let (mut payload, mut raw, mut reply) = ([0; 512], [0; 768], [0; 768]);
    let module = blink();
    let mut exchange = |raw: &[u8]| {
        let n = board
            .handle_raw_frame(raw, &mut scratch, &mut reply)
            .unwrap();
        let frame = decode_frame(&reply[..n]).unwrap();
        (frame.message_type == MessageType::RUN_REPORT)
            .then(|| decode_run_report_header(frame.payload).unwrap().0)
    };
    let f = session
        .program_begin_frame(1, &module, &mut payload, &mut raw)
        .unwrap();
    exchange(&raw[..f.len]);
    let f = session
        .program_chunk_frame(1, 0, &module, &mut payload, &mut raw)
        .unwrap();
    exchange(&raw[..f.len]);
    let f = session
        .program_end_frame(1, &mut payload, &mut raw)
        .unwrap();
    exchange(&raw[..f.len]);
    let f = session
        .run_background_frame(1, 12, &mut payload, &mut raw)
        .unwrap();
    let report = exchange(&raw[..f.len]).unwrap();
    assert_eq!(report.status, RunStatus::Running);
    // There is no method to call that would run more of it.
    let f = session.stop_frame(&mut raw).unwrap();
    assert_eq!(exchange(&raw[..f.len]).unwrap().status, RunStatus::Stopped);
}
