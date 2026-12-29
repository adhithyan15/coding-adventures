use std::collections::BTreeSet;

use board_vm_client::{BoardVmClient, ClientError, RunValue, TransportError};
use board_vm_device::DeviceDescriptor;
use board_vm_host::{
    write_blink_module, write_gpio_read_module, BlinkProgram, GpioReadProgram, HostSession,
    BLINK_MODULE_LEN, GPIO_READ_MODULE_LEN,
};
use board_vm_ir::CapabilitySet;
use board_vm_loopback::{FakeEvent, FakeHal};
use board_vm_protocol::{encode_wire_frame, MessageType, ProtocolError, RunStatus};
use board_vm_qualification_lab::{FakeBoard, LinkFault};
use board_vm_runtime::{BoardHal, BusKind, BusLines, GpioMode, HalError, Level};

#[path = "support/wifi.rs"]
mod wifi;

const PROGRAM_ID: u16 = 1;

#[derive(Debug, Clone, Copy)]
struct Profile {
    led_pin: u8,
    switch_pin: u8,
    window: usize,
}

struct ProfileHal {
    profile: Profile,
    recorder: FakeHal,
    fail_next_close: bool,
}

impl BoardHal for ProfileHal {
    // BVM22's release methods go to the recording fake, which drives nothing.
    const PIN_COUNT: u16 = <FakeHal as BoardHal>::PIN_COUNT;

    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.recorder.pwm_release(pin)
    }

    fn dac_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.recorder.dac_release(pin)
    }

    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        self.recorder.led_matrix_release()
    }

    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        self.recorder.i2c_close(token)
    }

    fn spi_close(&mut self, token: u32) -> Result<(), HalError> {
        self.recorder.spi_close(token)
    }

    fn uart_close(&mut self, token: u32) -> Result<(), HalError> {
        self.recorder.uart_close(token)
    }

    fn can_close(&mut self, token: u32) -> Result<(), HalError> {
        self.recorder.can_close(token)
    }

    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
        self.recorder.bus_lines(kind, bus)
    }

    fn fault_stop(&mut self) -> bool {
        self.recorder.fault_stop()
    }

    fn capabilities(&self) -> CapabilitySet {
        self.recorder.capabilities()
    }

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        if pin != u16::from(self.profile.led_pin) && pin != u16::from(self.profile.switch_pin) {
            return Err(HalError::InvalidPin);
        }
        let mode_matches_role = (pin == u16::from(self.profile.led_pin)
            && mode == GpioMode::Output)
            || (pin == u16::from(self.profile.switch_pin) && mode == GpioMode::Input);
        if !mode_matches_role {
            return Err(HalError::UnsupportedMode);
        }
        self.recorder.gpio_open(pin, mode)
    }

    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.recorder.gpio_write(token, level)
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.recorder.gpio_read(token)?;
        // The scripted switch is pushed. Its level is independent of the output.
        Ok(Level::High)
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        if std::mem::take(&mut self.fail_next_close) {
            return Err(HalError::BoardFault);
        }
        self.recorder.gpio_close(token)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.recorder.sleep_ms(duration_ms)
    }

    fn now_ms(&self) -> u32 {
        self.recorder.now_ms()
    }
}

fn profile_board<const PROGRAM: usize, const STACK: usize, const HANDLES: usize>(
    board_id: &'static str,
    profile: Profile,
) -> FakeBoard<ProfileHal, PROGRAM, STACK, HANDLES> {
    let descriptor = DeviceDescriptor {
        runtime_id: "bvm-fake-qualification",
        max_frame_payload: 96,
        ..DeviceDescriptor::blink_mvp(board_id, 0xFA4E_0001)
    };
    FakeBoard::new(
        descriptor,
        ProfileHal {
            profile,
            recorder: FakeHal::new(),
            fail_next_close: false,
        },
        profile.window,
    )
}

fn exercise<const PROGRAM: usize, const STACK: usize, const HANDLES: usize>(
    board_id: &'static str,
    profile: Profile,
) {
    let mut board = profile_board::<PROGRAM, STACK, HANDLES>(board_id, profile);
    let hal = board.device.hal_mut();
    assert_eq!(
        hal.gpio_open(u16::MAX, GpioMode::Output),
        Err(HalError::InvalidPin)
    );
    assert_eq!(
        hal.gpio_open(u16::from(profile.switch_pin), GpioMode::Output),
        Err(HalError::UnsupportedMode)
    );
    assert!(hal.recorder.events().is_empty());
    let mut client = BoardVmClient::<_, 256, 256, 256>::new(board);
    assert_eq!(
        client
            .hello_with_name("qualification", 7)
            .unwrap()
            .board_name,
        board_id
    );
    let caps = client.query_caps().unwrap();
    assert_eq!(caps.board_id, board_id);
    assert_eq!(caps.max_program_bytes, PROGRAM as u32);
    assert_eq!(caps.max_stack_values, STACK as u8);
    assert_eq!(caps.max_handles, HANDLES as u8);
    assert!(!caps.supports_store_program);

    let mut input = [0; GPIO_READ_MODULE_LEN];
    let len =
        write_gpio_read_module(GpioReadProgram::input(profile.switch_pin), &mut input).unwrap();
    client.upload_program(PROGRAM_ID, &input[..len]).unwrap();
    let read = client.run(PROGRAM_ID, 0, 16, 0).unwrap();
    assert_eq!(read.status, RunStatus::Halted);
    assert_eq!(read.open_handles, 0);
    assert_eq!(read.returns, [RunValue::Bool(true)]);

    let mut blink = [0; BLINK_MODULE_LEN];
    let program = BlinkProgram {
        pin: profile.led_pin,
        ..BlinkProgram::onboard_led()
    };
    let len = write_blink_module(program, &mut blink).unwrap();
    client.upload_program(PROGRAM_ID, &blink[..len]).unwrap();
    let run = client.run_background(PROGRAM_ID, 13).unwrap();
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(run.open_handles, 1);
    client.ping().unwrap();
    // The RUN's own background slice ends where blink's first sleep returns
    // (BVM03, "Instruction Budget"): a background slice stops at its first
    // check point, whatever budget the RUN asks for. One more slice runs the
    // second half of the lap.
    let poll = client
        .transport_mut()
        .device
        .poll_background(13)
        .unwrap()
        .unwrap();
    assert_eq!(poll.status, RunStatus::Running);
    let stopped = client.stop().unwrap();
    assert_eq!(stopped.status, RunStatus::Stopped);
    assert_eq!(stopped.open_handles, 0);

    let board = client.into_transport();
    let hal = board.device.hal();
    assert!(!hal.recorder.observer_overflowed());
    // One literal trace applies to every profile, modulo its explicit pin map.
    assert_eq!(
        hal.recorder.events(),
        &[
            FakeEvent::GpioOpen {
                pin: u16::from(profile.switch_pin),
                mode: GpioMode::Input,
                token: 1
            },
            FakeEvent::GpioRead { token: 1 },
            FakeEvent::GpioClose { token: 1 },
            FakeEvent::GpioOpen {
                pin: u16::from(profile.led_pin),
                mode: GpioMode::Output,
                token: 2
            },
            FakeEvent::GpioWrite {
                token: 2,
                level: Level::High
            },
            FakeEvent::SleepMs(250),
            FakeEvent::GpioWrite {
                token: 2,
                level: Level::Low
            },
            FakeEvent::SleepMs(250),
            FakeEvent::GpioClose { token: 2 },
        ]
    );
}

#[test]
fn seeded_packet_windows_preserve_catalog_trace() {
    let mut state = 0xA748_321Du32;
    for _ in 0..1024 {
        // Keep the tested link window independent of the declared BVM buffer limit.
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let window = 1 + state as usize % 64;
        exercise::<256, 8, 2>(
            "seeded-fake",
            Profile {
                led_pin: 13,
                switch_pin: 2,
                window,
            },
        );
    }
    println!("seed=0xA748321D schedules=1024 packet_windows=1..64");
}

#[test]
fn canonical_blink_control_message_wire_sizes() {
    let mut host = HostSession::new();
    let mut module = [0; BLINK_MODULE_LEN];
    let len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
    let mut payload = [0; 96];
    let mut raw = [0; 96];
    let mut wire = [0; 96];
    for (label, expected) in [
        ("PING", 10),
        ("STOP", 10),
        ("PROGRAM_BEGIN", 21),
        ("PROGRAM_CHUNK", 53),
        ("PROGRAM_END", 12),
    ] {
        let frame = match label {
            "PING" => host.ping_frame(&mut raw),
            "STOP" => host.stop_frame(&mut raw),
            "PROGRAM_BEGIN" => {
                host.program_begin_frame(PROGRAM_ID, &module[..len], &mut payload, &mut raw)
            }
            "PROGRAM_CHUNK" => {
                host.program_chunk_frame(PROGRAM_ID, 0, &module[..len], &mut payload, &mut raw)
            }
            "PROGRAM_END" => host.program_end_frame(PROGRAM_ID, &mut payload, &mut raw),
            _ => unreachable!(),
        }
        .unwrap();
        let n = encode_wire_frame(&raw[..frame.len], &mut wire).unwrap();
        assert_eq!(n, expected, "{label}");
        println!("{label} wire bytes={n}");
    }
}

#[test]
fn catalog_profiles_run_a_live_session_with_fake_effects() {
    let mut ids = BTreeSet::new();
    for row in include_str!("../boards.tsv").lines().skip(1) {
        let columns: Vec<_> = row.split('\t').collect();
        let [id, name, class, source] = columns.as_slice() else {
            panic!("bad board entry: {row}")
        };
        assert!(ids.insert(*id), "duplicate descriptor: {id}");
        assert!(
            !name.is_empty() && source.starts_with("https://"),
            "bad catalog record: {row}"
        );
        match *class {
            "tiny" => exercise::<96, 4, 1>(
                id,
                Profile {
                    led_pin: 1,
                    switch_pin: 2,
                    window: 1,
                },
            ),
            "bridge" => exercise::<256, 8, 2>(
                id,
                Profile {
                    led_pin: 13,
                    switch_pin: 2,
                    window: 7,
                },
            ),
            "native" => exercise::<512, 16, 8>(
                id,
                Profile {
                    led_pin: 25,
                    switch_pin: 3,
                    window: 64,
                },
            ),
            "packet" => exercise::<512, 8, 4>(
                id,
                Profile {
                    led_pin: 6,
                    switch_pin: 8,
                    window: 11,
                },
            ),
            "hosted" => exercise::<4096, 16, 8>(
                id,
                Profile {
                    led_pin: 17,
                    switch_pin: 27,
                    window: 128,
                },
            ),
            _ => panic!("unmodeled profile class: {class}"),
        }
        println!("{id}\t{name}\t{class}\tPASS");
    }
    assert!(
        ids.len() >= 30,
        "catalog run must cover the surveyed breadth"
    );
    println!(
        "{} catalog selectors exercised through shared fake profiles",
        ids.len()
    );
}

type FaultBoard = FakeBoard<ProfileHal, 256, 8, 2>;
type FaultClient = BoardVmClient<FaultBoard, 256, 256, 256>;

fn fault_board() -> FaultBoard {
    let profile = Profile {
        led_pin: 13,
        switch_pin: 2,
        window: 11,
    };
    profile_board("fault-board", profile)
}

fn client_with_blink(board: FaultBoard) -> FaultClient {
    let mut client = BoardVmClient::new(board);
    client.hello_with_name("qualification", 7).unwrap();
    let mut module = [0; BLINK_MODULE_LEN];
    let n = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
    client.upload_program(PROGRAM_ID, &module[..n]).unwrap();
    client
}

#[test]
fn run_fault_matrix_distinguishes_dispatch_from_reply_and_recovers_with_stop() {
    for fault in [
        LinkFault::DisconnectBeforeDispatch,
        LinkFault::DropReply,
        LinkFault::TruncateReply,
        LinkFault::CorruptReply,
        LinkFault::WrongRequestId,
    ] {
        let mut board = fault_board();
        board.fault = Some((MessageType::RUN, fault));
        let mut client = client_with_blink(board);
        let error = client.run_background(PROGRAM_ID, 13).unwrap_err();
        match fault {
            LinkFault::CorruptReply => {
                assert_eq!(error, ClientError::Protocol(ProtocolError::BadCrc))
            }
            LinkFault::WrongRequestId => {
                assert!(matches!(error, ClientError::RequestIdMismatch { .. }))
            }
            _ => assert_eq!(error, ClientError::Transport(TransportError::Io)),
        }
        assert_eq!(client.stop().unwrap().open_handles, 0);
        client.ping().unwrap();
        let board = client.into_transport();
        let events = board.device.hal().recorder.events();
        if fault == LinkFault::DisconnectBeforeDispatch {
            assert!(events.is_empty());
        } else {
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, FakeEvent::GpioOpen { .. }))
                    .count(),
                1
            );
            assert!(matches!(
                events.last(),
                Some(FakeEvent::GpioClose { token: 1 })
            ));
        }
        println!("{fault:?}: RUN refused or completion unknown, STOP/PING recovered");
    }
}

#[test]
fn failed_hal_close_refuses_stop_then_retries_cleanup_once() {
    let mut board = fault_board();
    board.device.hal_mut().fail_next_close = true;
    let mut client = client_with_blink(board);
    assert_eq!(
        client.run_background(PROGRAM_ID, 13).unwrap().open_handles,
        1
    );
    let error = client.stop().unwrap_err();
    assert!(
        matches!(error, ClientError::Board(error) if error.message == "resource cleanup failed")
    );
    assert_eq!(client.stop().unwrap().open_handles, 0);
    let board = client.into_transport();
    let events = board.device.hal().recorder.events();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, FakeEvent::GpioClose { token: 1 }))
            .count(),
        1
    );
    assert!(!board.device.is_background_running());
}
