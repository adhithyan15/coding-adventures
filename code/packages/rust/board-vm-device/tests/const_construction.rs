//! # Building a device where the image lays it out
//!
//! Firmware used to build the device at boot, `Some(Live { device:
//! BoardVmDevice::new(..), .. })`, which made the whole device (an 8 KB
//! program buffer and all) a stack temporary before moving it into a static.
//! On the ESP32 that overflowed the Arduino loop task's 8 KB stack and the
//! board crash-looped; the Uno R4 WiFi's main stack is 1 KB, where the same
//! code would overwrite memory silently. The constructors are now `const fn`,
//! so a firmware image can declare the device as a `static` initialised at
//! build time, and set the per-boot nonce afterwards.
//!
//! These tests pin both halves: the constructors stay usable in a `const`
//! (a regression is a compile error here), and `set_board_nonce` changes the
//! nonce HELLO reports and nothing else.

mod common;

use board_vm_device::{
    BoardVmDevice, DeviceDescriptor, DeviceStreamEndpoint, BLINK_MVP_CAPABILITIES,
};
use board_vm_ir::CapabilitySet;
use board_vm_protocol::*;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Runtime};
use common::*;

/// A HAL with no state, so it can be built in a `const`.
struct ConstHal;

impl BoardHal for ConstHal {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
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
    fn fault_stop(&mut self) -> bool {
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }
    fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        Ok(1)
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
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
}

/// A stream with no state, for the endpoint's `const` constructor.
struct NoStream;

const DESCRIPTOR: DeviceDescriptor<'static> = DeviceDescriptor::blink_mvp("const-board", 0);

// Each of these is evaluated by the compiler. If a constructor stops being a
// `const fn`, this file no longer compiles.
const RUNTIME: Runtime<ConstHal, 32, 16> = Runtime::new(ConstHal);
const DEVICE: BoardVmDevice<'static, ConstHal, 8192, 32, 16> =
    BoardVmDevice::new(DESCRIPTOR, ConstHal);
const ENDPOINT: DeviceStreamEndpoint<NoStream> = DeviceStreamEndpoint::new(NoStream);

#[test]
fn constructors_are_usable_at_build_time() {
    let device = DEVICE;
    assert_eq!(device.descriptor(), DESCRIPTOR);
    assert_eq!(device.loaded_program_id(), None);
    assert!(!device.is_background_running());
    let runtime = RUNTIME;
    assert_eq!(runtime.hal().now_ms(), 0);
    let _ = ENDPOINT.into_inner();
}

fn hello_nonce(device: &mut Device) -> u32 {
    let payload = expect_type(device, &hello_frame(), MessageType::HELLO_ACK, "hello");
    decode_hello_ack(&payload).expect("hello ack").board_nonce
}

#[test]
fn set_board_nonce_changes_the_nonce_and_nothing_else() {
    let mut descriptor = DeviceDescriptor::blink_mvp("fake-board", 7);
    descriptor.capabilities = &BLINK_MVP_CAPABILITIES;
    descriptor.supports_store_program = true;
    let mut device: Device = BoardVmDevice::new(descriptor, FakeBoard::default());
    assert_eq!(hello_nonce(&mut device), 7);

    for nonce in [0, 1, 0xdead_beef, u32::MAX] {
        device.set_board_nonce(nonce);
        assert_eq!(hello_nonce(&mut device), nonce);
        let after = device.descriptor();
        assert_eq!(
            DeviceDescriptor {
                board_nonce: 7,
                ..after
            },
            descriptor,
            "only the nonce may change"
        );
    }
}
