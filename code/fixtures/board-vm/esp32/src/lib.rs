#![no_std]

use core::{panic::PanicInfo, slice, str};

use board_vm_device::{BoardVmDevice, DeviceByteStream, DeviceDescriptor};
use board_vm_esp32::{
    esp32_device_descriptor, Esp32Backend, Esp32Board, Esp32Device, ESP32_DEVKIT_V1,
};
use board_vm_esp32_firmware::{esp32_endpoint, serve_esp32_available, Esp32ServerEndpoint};
use board_vm_runtime::{GpioMode, HalError, Level};

const LED: u8 = 2;
const UART: u8 = 0;
const BLE: u8 = 1;

extern "C" {
    fn bench_read(route: u8) -> i32;
    fn bench_write(route: u8, bytes: *const u8, len: usize) -> bool;
    fn bench_gpio_configure(pin: u8, mode: u8);
    fn bench_gpio_write(pin: u8, high: bool);
    fn bench_gpio_read(pin: u8) -> bool;
    fn bench_millis() -> u32;
    fn bench_delay(ms: u16);
    fn abort() -> !;
}

struct LedBackend;

impl Esp32Backend for LedBackend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        if pin != LED {
            return Err(HalError::InvalidPin);
        }
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        unsafe { bench_gpio_configure(pin, mode) };
        Ok(())
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        if pin != LED {
            return Err(HalError::InvalidPin);
        }
        unsafe { bench_gpio_write(pin, level == Level::High) };
        Ok(())
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        if pin != LED {
            return Err(HalError::InvalidPin);
        }
        Ok(if unsafe { bench_gpio_read(pin) } {
            Level::High
        } else {
            Level::Low
        })
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        unsafe { bench_delay(duration_ms) };
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        unsafe { bench_millis() }
    }
}

struct Wire(u8);

impl DeviceByteStream for Wire {
    type Error = ();

    fn read_byte(&mut self) -> Result<u8, ()> {
        self.try_read_byte()?.ok_or(())
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, ()> {
        let received = unsafe { bench_read(self.0) };
        Ok(u8::try_from(received).ok())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ()> {
        unsafe { bench_write(self.0, bytes.as_ptr(), bytes.len()) }
            .then_some(())
            .ok_or(())
    }
}

struct Server {
    device: Esp32Device<LedBackend>,
    uart: Esp32ServerEndpoint<Wire>,
    ble: Esp32ServerEndpoint<Wire>,
    was_running: bool,
}

// The Arduino loop task owns this state. Neither transport callback calls Rust.
static mut SERVER: Option<Server> = None;

#[no_mangle]
unsafe extern "C" fn bench_vm_init(runtime_id: *const u8, len: usize, nonce: u32) {
    // The sketch provides immutable static storage, filled before this call.
    let runtime_id = str::from_utf8(slice::from_raw_parts(runtime_id, len)).unwrap();
    let descriptor = DeviceDescriptor {
        runtime_id,
        ..esp32_device_descriptor(&ESP32_DEVKIT_V1, nonce)
    };
    SERVER = Some(Server {
        device: BoardVmDevice::new(descriptor, Esp32Board::devkit_v1(LedBackend)),
        uart: esp32_endpoint(Wire(UART)),
        ble: esp32_endpoint(Wire(BLE)),
        was_running: false,
    });

    #[cfg(feature = "embedded-boot")]
    if let Some(server) = (&mut *(&raw mut SERVER)).as_mut() {
        run_embedded_boot(server);
    }
}

#[cfg(feature = "embedded-boot")]
fn run_embedded_boot(server: &mut Server) {
    use board_vm_ir::parse_module;
    use board_vm_runtime::RunStatus;

    static MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded-module.bvm"));
    // Keep the module as data supplied to the runtime in the optimized image.
    let module = parse_module(core::hint::black_box(MODULE)).expect("validated embedded module");
    let report = server
        .device
        .runtime_mut()
        .run_module(&module, 64)
        .expect("embedded GPIO execution");
    assert_eq!(report.status, RunStatus::Halted);
    assert_eq!(report.open_handles, 0);
}

#[no_mangle]
unsafe extern "C" fn bench_vm_poll(reset_ble: bool) {
    let Some(server) = (&mut *(&raw mut SERVER)).as_mut() else {
        return;
    };
    if reset_ble {
        server.ble = esp32_endpoint(Wire(BLE));
    }
    let _ = serve_esp32_available(&mut server.uart, &mut server.device);
    let _ = serve_esp32_available(&mut server.ble, &mut server.device);
    let _ = server.device.poll_background(64);

    let running = server.device.background_program_id().is_some();
    if server.was_running && !running {
        // This fixture owns GPIO2 and leaves the indicator dark on STOP.
        bench_gpio_configure(LED, 1);
        bench_gpio_write(LED, false);
    }
    server.was_running = running;
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    unsafe { abort() }
}
