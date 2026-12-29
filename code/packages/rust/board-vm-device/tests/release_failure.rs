//! # When a release keeps failing (BVM22, "When release fails")
//!
//! A release that fails is fail-closed: the runtime keeps the resource
//! recorded and refuses every run (`CleanupPending`) until a release
//! succeeds. Two things must still hold while it does, and one way out must
//! exist:
//!
//! | situation                                   | the device                                        |
//! |---------------------------------------------|---------------------------------------------------|
//! | any release fails (a run's own, STOP, a discard) | calls the fault-stop hook: no pin stays driven while it waits for the host |
//! | `BOOTLOADER_REBOOT` while a release fails   | fault-stops and reboots anyway: the board can always be reflashed |
//! | `RESET_VM` while a release fails            | fault-stops, forgets every pin resource (undriven by the hook) and every socket, answers which sockets it abandoned, and runs are allowed again |
//!
//! The board here is the case that motivated this: a socket whose close
//! never succeeds (a dead Wi-Fi link), next to a GPIO pin. (A failure of a
//! pin's own release, answered by `RESET_VM` as a plain reset because the
//! hook undrove the pin, is in `hostile_input.rs`.)

mod common;

use board_vm_device::{BoardVmDevice, DeviceDescriptor, ERROR_BOARD_FAULT};
use board_vm_ir::{
    CapabilitySet, Op, CAP_GPIO_OPEN, CAP_NETWORK_TCP_CLOSE, CAP_NETWORK_TCP_OPEN,
    CAP_TIME_SLEEP_MS,
};
use board_vm_protocol::*;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};
use common::{assemble, crc32, module};

/// GPIO and TCP, with a TCP close that fails while `dead_socket` is set.
#[derive(Default)]
struct DeadSocketBoard {
    dead_socket: bool,
    /// `gpio_close` fails and the pin stays driven.
    dead_pin: bool,
    /// The fault-stop hook's releases fail: pins stay driven and it answers
    /// `false`.
    stop_fails: bool,
    reboot: bool,
    driven_pins: Vec<u16>,
    open_sockets: u32,
    fault_stops: u32,
    socket_closes: u32,
}

impl BoardHal for DeadSocketBoard {
    const PIN_COUNT: u16 = 32;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    /// Undrives every pin; cannot reach the socket.
    fn fault_stop(&mut self) -> bool {
        self.fault_stops += 1;
        if self.stop_fails {
            return false;
        }
        self.driven_pins.clear();
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }
    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp().with_network_tcp()
    }
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.driven_pins.push(pin);
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        if self.dead_pin {
            return Err(HalError::BoardFault);
        }
        self.driven_pins.retain(|&pin| u32::from(pin) != token);
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
    fn network_tcp_open(&mut self, _interface: u16, _ip: u32, _port: u16) -> Result<u32, HalError> {
        self.open_sockets += 1;
        Ok(9)
    }
    fn network_tcp_close(&mut self, _token: u32) -> Result<(), HalError> {
        self.socket_closes += 1;
        if self.dead_socket {
            return Err(HalError::BoardFault);
        }
        self.open_sockets -= 1;
        Ok(())
    }
    fn supports_bootloader_reboot(&self) -> bool {
        true
    }
    fn reboot_to_bootloader(&mut self) -> Result<(), HalError> {
        self.reboot = true;
        Ok(())
    }
}

const CAPABILITIES: [CapabilityDescriptor<'static>; 4] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_NETWORK_TCP_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "network.tcp.open",
    },
    CapabilityDescriptor {
        id: CAP_NETWORK_TCP_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "network.tcp.close",
    },
];

type Device = BoardVmDevice<'static, DeadSocketBoard, 256, 16, 4>;

fn device() -> Device {
    let descriptor = DeviceDescriptor {
        capabilities: &CAPABILITIES,
        ..DeviceDescriptor::blink_mvp("dead-socket", 1)
    };
    BoardVmDevice::new(
        descriptor,
        DeadSocketBoard {
            dead_socket: true,
            ..DeadSocketBoard::default()
        },
    )
}

/// Open pin 3 and a socket, then halt without keep: the halt's release
/// closes the pin and fails on the socket.
fn pin_and_socket_module() -> Vec<u8> {
    let code = assemble(&[
        Op::PushU16(3),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::PushU16(0),
        Op::PushU32(0x0A00_0001),
        Op::PushU16(80),
        Op::CallU16(CAP_NETWORK_TCP_OPEN),
        Op::Halt,
    ]);
    module(0, 8, &code, &[])
}

fn send(device: &mut Device, raw: &[u8]) -> (MessageType, Vec<u8>) {
    let mut payload = [0u8; 1024];
    let mut frame = [0u8; 1024];
    let len = device
        .handle_raw_frame(raw, &mut payload, &mut frame)
        .unwrap();
    let response = decode_frame(&frame[..len]).unwrap();
    (response.message_type, response.payload.to_vec())
}

fn request(message_type: MessageType, request_id: u16, payload: &[u8]) -> Vec<u8> {
    common::request(message_type, request_id, payload)
}

fn upload(device: &mut Device, bytes: &[u8]) {
    let mut out = [0u8; 32];
    let len = encode_program_begin(
        &ProgramBegin {
            program_id: 7,
            format: ProgramFormat::BvmModule,
            total_len: bytes.len() as u32,
            program_crc32: crc32(bytes),
        },
        &mut out,
    )
    .unwrap();
    assert_eq!(
        send(device, &request(MessageType::PROGRAM_BEGIN, 2, &out[..len])).0,
        MessageType::PROGRAM_BEGIN
    );
    let mut out = vec![0u8; bytes.len() + 32];
    let len = encode_program_chunk(
        &ProgramChunk {
            program_id: 7,
            offset: 0,
            bytes,
        },
        &mut out,
    )
    .unwrap();
    assert_eq!(
        send(device, &request(MessageType::PROGRAM_CHUNK, 3, &out[..len])).0,
        MessageType::PROGRAM_CHUNK
    );
    let mut out = [0u8; 16];
    let len = encode_program_end(&ProgramEnd { program_id: 7 }, &mut out).unwrap();
    assert_eq!(
        send(device, &request(MessageType::PROGRAM_END, 4, &out[..len])).0,
        MessageType::PROGRAM_END
    );
}

fn run_frame() -> Vec<u8> {
    let mut out = [0u8; 32];
    let len = encode_run_request(
        &RunRequest {
            program_id: 7,
            flags: 0,
            instruction_budget: 100,
            time_budget_ms: 0,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::RUN, 5, &out[..len])
}

fn error(response: (MessageType, Vec<u8>)) -> (u16, String) {
    assert_eq!(response.0, MessageType::ERROR);
    let error = decode_error_payload(&response.1).unwrap();
    (error.code, error.message.to_string())
}

/// A run whose own release fails: reported as a cleanup failure, and the
/// pin it drove is undriven at once by the fault-stop hook.
fn failed_run(device: &mut Device) {
    upload(device, &pin_and_socket_module());
    assert_eq!(
        error(send(device, &run_frame())),
        (ERROR_BOARD_FAULT, "resource cleanup failed".to_string())
    );
    assert_eq!(device.hal().fault_stops, 1);
    assert!(device.hal().driven_pins.is_empty());
    assert!(device.runtime().cleanup_pending());
}

#[test]
fn a_failed_release_stops_the_pins_and_stop_keeps_failing_closed() {
    let mut device = device();
    failed_run(&mut device);
    // STOP retries and fails again: another fault-stop, still pending.
    assert_eq!(
        error(send(&mut device, &request(MessageType::STOP, 6, &[]))),
        (ERROR_BOARD_FAULT, "resource cleanup failed".to_string())
    );
    assert_eq!(device.hal().fault_stops, 2);
    // Runs stay refused, and touch nothing.
    let closes = device.hal().socket_closes;
    assert_eq!(error(send(&mut device, &run_frame())).0, ERROR_BOARD_FAULT);
    assert_eq!(device.hal().socket_closes, closes);
    // Once the socket can close, STOP completes the release.
    device.hal_mut().dead_socket = false;
    assert_eq!(
        send(&mut device, &request(MessageType::STOP, 7, &[])).0,
        MessageType::RUN_REPORT
    );
    assert!(!device.runtime().holds_resources());
    assert_eq!(device.hal().open_sockets, 0);
}

#[test]
fn reset_vm_abandons_the_socket_says_so_and_allows_runs_again() {
    let mut device = device();
    failed_run(&mut device);
    let (code, message) = error(send(&mut device, &request(MessageType::RESET_VM, 8, &[])));
    assert_eq!(code, ERROR_BOARD_FAULT);
    assert_eq!(message, "reset; abandoned tcp sockets");
    // The VM is reset all the same: nothing recorded, nothing refused.
    assert_eq!(device.hal().fault_stops, 2);
    assert!(!device.runtime().cleanup_pending());
    assert!(!device.runtime().holds_resources());
    // A second RESET_VM has nothing to abandon.
    let (kind, payload) = send(&mut device, &request(MessageType::RESET_VM, 9, &[]));
    assert_eq!(kind, MessageType::RESET_VM);
    assert!(payload.is_empty());
    // And the program runs again (its socket close works now).
    device.hal_mut().dead_socket = false;
    assert_eq!(send(&mut device, &run_frame()).0, MessageType::RUN_REPORT);
    assert!(!device.runtime().holds_resources());
}

#[test]
fn bootloader_reboot_proceeds_after_a_failed_release() {
    let mut device = device();
    failed_run(&mut device);
    let (kind, payload) = send(
        &mut device,
        &request(MessageType::BOOTLOADER_REBOOT, 10, &[]),
    );
    assert_eq!(kind, MessageType::BOOTLOADER_REBOOT);
    assert!(payload.is_empty());
    assert!(device.take_bootloader_reboot_requested());
    assert_eq!(device.hal().fault_stops, 2);
    assert!(device.hal().driven_pins.is_empty());
}

/// Security round 2, item 1. A pin whose close fails, and a fault-stop hook
/// whose own releases fail: `RESET_VM` still resets the VM (the board must
/// not lock) but answers `BoardFault`, "reset; pins may still be driven",
/// never the empty success. Once the hook works again, `RESET_VM` is clean.
#[test]
fn reset_vm_reports_a_pin_the_fault_stop_could_not_undrive() {
    let descriptor = DeviceDescriptor {
        capabilities: &CAPABILITIES,
        ..DeviceDescriptor::blink_mvp("dead-pin", 1)
    };
    let mut device: Device = BoardVmDevice::new(
        descriptor,
        DeadSocketBoard {
            dead_pin: true,
            stop_fails: true,
            ..DeadSocketBoard::default()
        },
    );
    upload(&mut device, &pin_and_socket_module());
    assert_eq!(
        error(send(&mut device, &run_frame())),
        (ERROR_BOARD_FAULT, "resource cleanup failed".to_string())
    );
    assert_eq!(device.hal().driven_pins, [3]);
    let (code, message) = error(send(&mut device, &request(MessageType::RESET_VM, 8, &[])));
    assert_eq!(code, ERROR_BOARD_FAULT);
    assert_eq!(message, "reset; pins may still be driven");
    assert_eq!(device.hal().fault_stops, 2);
    // The VM was reset all the same, and the pin is reported, not hidden.
    assert!(!device.runtime().cleanup_pending());
    assert!(!device.runtime().holds_resources());
    assert_eq!(device.hal().driven_pins, [3]);
    // With a working hook and pin, the program runs and RESET_VM is clean.
    device.hal_mut().stop_fails = false;
    device.hal_mut().dead_pin = false;
    assert_eq!(send(&mut device, &run_frame()).0, MessageType::RUN_REPORT);
    let (kind, payload) = send(&mut device, &request(MessageType::RESET_VM, 9, &[]));
    assert_eq!(kind, MessageType::RESET_VM);
    assert!(payload.is_empty());
}
