//! `run`, `run .. foreground` and `clock` against the real device dispatcher.
//!
//! `sim://` carries a background run on to its budget after answering, so what
//! a real board's first answer looks like is pinned against
//! `board-vm-device` alone.

mod common;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_device::{BoardVmDevice, DeviceDescriptor};
use board_vm_loopback::FakeHal;
use board_vm_session::session::Session;
use board_vm_session::transport::{Connector, EventSource};
use common::{converse, sim};

struct Device {
    device: BoardVmDevice<'static, FakeHal, 512, 8, 8>,
    payload: [u8; 512],
}

impl RawFrameTransport for Device {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.device
            .handle_raw_frame(request, &mut self.payload, out)
            .map_err(|_| TransportError::Io)
    }
}

impl EventSource for Device {}

fn device() -> Connector<Device> {
    Box::new(|| {
        Ok((
            "device".to_owned(),
            Device {
                device: BoardVmDevice::new(
                    DeviceDescriptor::blink_mvp("test-board", 1),
                    FakeHal::new(),
                ),
                payload: [0; 512],
            },
        ))
    })
}

/// Three laps of a countdown, 18 instructions. A background slice is one
/// lap (BVM22), so the backward jump is where the first slice ends; a
/// straight-line program of any length would finish inside it.
const LONG: &str = "upload 1 asm push_u32:3 label:top push_u32:1 sub_u32 dup nez_u32 \
jump_if_true:top drop halt";

#[test]
fn a_real_device_only_finishes_a_long_program_in_the_foreground() {
    let input = format!("{LONG}\nrun 1 1000\nrun 1 1000 foreground\nrun 1 5 foreground\n");
    let (status, lines) = converse(device(), input.as_bytes());
    assert_eq!(status, 0);
    assert!(
        lines[2].contains(" status=running instructions=6 "),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].contains(" status=halted instructions=18 "),
        "{}",
        lines[3]
    );
    assert!(
        lines[4].contains(" status=budget_exceeded instructions=6 "),
        "{}",
        lines[4]
    );
}

#[test]
fn the_clock_is_the_injected_one_and_never_touches_the_board() {
    let mut ticks = 0;
    let mut session = Session::new(sim()).with_clock(Box::new(move || {
        ticks += 7;
        ticks
    }));
    assert_eq!(session.respond(b"clock").0, "ok clock monotonic_us=7");
    assert_eq!(session.respond(b"clock").0, "ok clock monotonic_us=14");
    assert!(session
        .respond(b"clock now")
        .0
        .starts_with("err clock kind=bad_arguments "));
    // The default clock only goes forward.
    let mut session = Session::new(sim());
    let read = |session: &mut Session<_>| {
        let line = session.respond(b"clock").0;
        line.rsplit('=').next().unwrap().parse::<u64>().unwrap()
    };
    let first = read(&mut session);
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert!(read(&mut session) >= first + 1_000);
}
