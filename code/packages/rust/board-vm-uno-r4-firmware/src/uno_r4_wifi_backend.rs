#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_runtime::ByteBuffer;
use board_vm_runtime::{GpioMode, HalError, Level};
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_uart::BlockingUart;
use board_vm_uno_r4::cycle_clock;
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_uno_r4::wifi_firmware;
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_uno_r4::wifi_gpio::PfsRegisters;
use board_vm_uno_r4::wifi_gpio::{self, WifiPinClaims};
use board_vm_uno_r4::UnoR4Backend;

use crate::uno_r4_wifi_clock as clock;
use crate::uno_r4_wifi_gpio::UnoR4WifiPfs;
use crate::uno_r4_wifi_led::{UnoR4WifiLed, UNO_R4_WIFI_LED_PIN};
use crate::uno_r4_wifi_led_matrix::UnoR4WifiLedMatrix;
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use crate::uno_r4_wifi_release::{self, UnoR4WifiReleasePort};

/// The one way a pin function register is written: unlocked, written and
/// relocked with interrupts masked. The UART crate is handed it.
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
fn pfs_write(port: u8, bit: u8, value: u32) {
    UnoR4WifiPfs.write_pfs(port, bit, value);
}

pub struct UnoR4WifiLedBackend {
    led: Option<UnoR4WifiLed>,
    pins: UnoR4WifiPfs,
    claims: WifiPinClaims,
    /// A program has D13 open, so status blinks must leave it alone: it may
    /// be an input with something else driving it.
    program_holds_led: bool,
    matrix: UnoR4WifiLedMatrix,
}

impl UnoR4WifiLedBackend {
    pub fn new() -> Self {
        // The first read is the clock's zero: now, at boot.
        clock::read();
        Self {
            led: None,
            pins: UnoR4WifiPfs,
            claims: WifiPinClaims::new(),
            program_holds_led: false,
            matrix: UnoR4WifiLedMatrix::new(),
        }
    }

    pub fn set_led(&mut self, level: Level) {
        let led = self.led.get_or_insert_with(UnoR4WifiLed::configure_output);
        match level {
            Level::Low => led.set_low(),
            Level::High => led.set_high(),
        }
    }

    /// The wait for status blinks and fault loops. There is nobody to tell
    /// if its length is unknown, so it is dropped here; a program's sleep
    /// goes through `sleep_ms`, which faults.
    pub fn pause_ms(&mut self, duration_ms: u32) {
        let _length = clock::sleep_ms(duration_ms);
    }

    pub fn blink_pattern(&mut self, pulses: u8, on_ms: u32, off_ms: u32) {
        if self.program_holds_led {
            return;
        }
        for _ in 0..pulses {
            self.set_led(Level::High);
            self.pause_ms(on_ms);
            self.set_led(Level::Low);
            self.pause_ms(off_ms);
        }
    }

    pub fn refresh_led_matrix_once(&mut self) {
        // The main loop calls this as it idles, which also keeps the clock
        // from missing a wrap of the cycle counter (every 89 s).
        clock::read();
        self.matrix.refresh_once();
    }
}

impl Default for UnoR4WifiLedBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl UnoR4Backend for UnoR4WifiLedBackend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        wifi_gpio::configure(&mut self.pins, &mut self.claims, pin, mode)?;
        if pin == UNO_R4_WIFI_LED_PIN {
            self.led = None;
            self.program_holds_led = true;
        }
        Ok(())
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        wifi_gpio::write(&mut self.pins, &self.claims, pin, level)
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        wifi_gpio::read(&mut self.pins, pin)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        cycle_clock::hal_sleep(clock::read, u32::from(duration_ms))
    }

    fn now_ms(&self) -> u32 {
        clock::read().trusted_millis()
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        cycle_clock::hal_time(clock::read())
    }

    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.matrix.set_frame(frame);
        Ok(())
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // This backend drives two things: the header pins a program opens (and
    // D13 for status blinks) and the LED matrix. It offers no PWM, DAC or
    // bus (`supports_*` are all false, so the board refuses those calls
    // before they reach it), so the releases of those have nothing to undo.

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        if pin == UNO_R4_WIFI_LED_PIN {
            self.led = None;
            self.program_holds_led = false;
        }
        wifi_gpio::release(&mut self.pins, &mut self.claims, pin)
    }

    fn release_pwm(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn release_dac(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }

    /// Blank the matrix and turn its charlieplexed pins back to inputs.
    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.matrix.clear();
        Ok(())
    }

    fn close_i2c(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn close_spi(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn close_uart(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn close_can(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
pub struct UnoR4WifiPwmBackend {
    inner: UnoR4WifiLedBackend,
    uart: Option<board_vm_uno_r4_uart::UnoR4WifiSerialUart>,
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4WifiPwmBackend {
    pub fn new() -> Self {
        Self {
            inner: UnoR4WifiLedBackend::new(),
            uart: None,
        }
    }

    pub fn set_led(&mut self, level: Level) {
        self.inner.set_led(level);
    }

    pub fn pause_ms(&mut self, duration_ms: u32) {
        self.inner.pause_ms(duration_ms);
    }

    pub fn blink_pattern(&mut self, pulses: u8, on_ms: u32, off_ms: u32) {
        self.inner.blink_pattern(pulses, on_ms, off_ms);
    }

    pub fn refresh_led_matrix_once(&mut self) {
        self.inner.refresh_led_matrix_once();
    }

    fn uart(
        &mut self,
        bus: u8,
    ) -> Result<&mut board_vm_uno_r4_uart::UnoR4WifiSerialUart, HalError> {
        uno_r4_wifi_release::open_uart(bus)?;
        if self.uart.is_none() {
            self.uart = Some(
                board_vm_uno_r4_uart::UnoR4WifiSerialUart::new(pfs_write, clock::idle_read)
                    .map_err(|_| HalError::UnsupportedMode)?,
            );
        }
        self.uart.as_mut().ok_or(HalError::BoardFault)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl Default for UnoR4WifiPwmBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4Backend for UnoR4WifiPwmBackend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        self.inner.configure_gpio(pin, mode)
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.inner.write_gpio(pin, level)
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        self.inner.read_gpio(pin)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.inner.sleep_ms(duration_ms)
    }

    fn now_ms(&self) -> u32 {
        self.inner.now_ms()
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        self.inner.read_clock_ms()
    }

    fn supports_pwm(&self) -> bool {
        true
    }

    fn supports_adc(&self) -> bool {
        true
    }

    fn supports_dac(&self) -> bool {
        true
    }

    fn supports_i2c(&self) -> bool {
        true
    }

    fn supports_spi(&self) -> bool {
        true
    }

    fn supports_uart(&self) -> bool {
        true
    }

    fn supports_bootloader_reboot(&self) -> bool {
        true
    }

    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.inner.led_matrix_frame(frame)
    }

    fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
        if unsafe { board_io_ffi::board_vm_uno_r4_pwm_write(pin, duty) } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        let mut sample = 0;
        if unsafe { board_io_ffi::board_vm_uno_r4_adc_read(pin, &mut sample) } {
            Ok(sample)
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn write_dac_u12(&mut self, pin: u8, sample: u16) -> Result<(), HalError> {
        if unsafe { board_io_ffi::board_vm_uno_r4_dac_write_u12(pin, sample) } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    /// Only the header bus: the Qwiic bus is outside the bridge's pin
    /// table, so the Arduino core cannot configure it.
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::open_i2c(bus)
    }

    fn open_spi(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn open_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.uart(bus)?;
        Ok(())
    }

    fn write_uart(&mut self, bus: u8, byte: u8) -> Result<(), HalError> {
        let uart = self.uart(bus)?;
        uart.write_byte(byte).map_err(|_| HalError::BoardFault)?;
        uart.flush().map_err(|_| HalError::BoardFault)
    }

    /// One byte for a program's `uart.read`, waiting at most the port's
    /// limit (`UNO_R4_UART_WAIT_LIMIT_US`, the I2C timeout). With nothing
    /// arriving the read used to spin for ever, so the board never served
    /// `STOP` or `RESET_VM` again and its outputs stayed driven; now it
    /// fails, and the run's fault releases what the program held. A timeout,
    /// like a line error, is the board's `BoardFault`: `HalError` has no
    /// timeout of its own.
    fn read_uart(&mut self, bus: u8) -> Result<u8, HalError> {
        self.uart(bus)?
            .read_byte_within_limit()
            .map_err(|_| HalError::BoardFault)
    }

    fn transfer_spi(
        &mut self,
        bus: u8,
        cs_pin: u8,
        write_bytes: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let mut bytes = [0u8; board_vm_ir::MAX_BYTE_BUFFER_LEN];
        let mut actual_read_len = 0;
        if unsafe {
            board_io_ffi::board_vm_uno_r4_spi_transfer(
                bus,
                cs_pin,
                write_bytes.as_ptr(),
                write_bytes.len(),
                bytes.as_mut_ptr(),
                read_len as usize,
                &mut actual_read_len,
            )
        } {
            ByteBuffer::from_slice(&bytes[..actual_read_len]).map_err(|_| HalError::UnsupportedMode)
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn write_i2c_u8(&mut self, bus: u8, address: u16, byte: u8) -> Result<(), HalError> {
        wifi_firmware::wire_result(unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_write_u8(bus, address, byte)
        })
    }

    fn write_i2c(&mut self, bus: u8, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        wifi_firmware::wire_result(unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_write(bus, address, bytes.as_ptr(), bytes.len())
        })
    }

    fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
        let mut byte = 0;
        wifi_firmware::wire_result(unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_read_u8(bus, address, &mut byte)
        })?;
        Ok(byte)
    }

    fn read_i2c(&mut self, bus: u8, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        let mut bytes = [0u8; board_vm_ir::MAX_BYTE_BUFFER_LEN];
        let mut read_len = 0;
        wifi_firmware::wire_result(unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_read(
                bus,
                address,
                bytes.as_mut_ptr(),
                len as usize,
                &mut read_len,
            )
        })?;
        ByteBuffer::from_slice(&bytes[..read_len]).map_err(|_| HalError::UnsupportedMode)
    }

    fn transfer_i2c(
        &mut self,
        bus: u8,
        address: u16,
        write_bytes: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let mut bytes = [0u8; board_vm_ir::MAX_BYTE_BUFFER_LEN];
        let mut actual_read_len = 0;
        wifi_firmware::wire_result(unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_transfer(
                bus,
                address,
                write_bytes.as_ptr(),
                write_bytes.len(),
                bytes.as_mut_ptr(),
                read_len as usize,
                &mut actual_read_len,
            )
        })?;
        ByteBuffer::from_slice(&bytes[..actual_read_len]).map_err(|_| HalError::UnsupportedMode)
    }

    fn reboot_to_bootloader(&mut self) -> Result<(), HalError> {
        board_vm_uno_r4_usb_cdc::reboot_to_bootloader()
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // The policy (which bus goes where, which buses were never opened) is
    // `uno_r4_wifi_release`, tested off the board against a model of the
    // bridge; `BridgePort` below is the real bridge it drives.

    /// Only D13 (the LED) is ever configured as GPIO by this backend; its
    /// other outputs are released by their own releases.
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.inner.release_gpio(pin)
    }

    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::release_pwm(&mut BridgePort, pin)
    }

    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::release_dac(&mut BridgePort, pin)
    }

    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.inner.release_led_matrix()
    }

    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::close_i2c(&mut BridgePort, bus)
    }

    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::close_spi(&mut BridgePort, bus)
    }

    /// Drop the UART handle, then stop SCI9 and undrive D22 and D23.
    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        if bus == board_vm_uno_r4::UNO_R4_WIFI_D22_D23_UART_BUS.bus {
            self.uart = None;
        }
        uno_r4_wifi_release::close_uart(&mut BridgePort, bus)
    }

    /// This backend offers no CAN (`supports_can` is false): nothing opened.
    fn close_can(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }
}

/// The real bridge behind `UnoR4WifiReleasePort`: the C++ entry points, and
/// the UART crate's register release for Serial1.
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
struct BridgePort;

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4WifiReleasePort for BridgePort {
    fn pwm_release(&mut self, pin: u8) -> bool {
        unsafe { board_io_ffi::board_vm_uno_r4_pwm_release(pin) }
    }
    fn dac_release(&mut self, pin: u8) -> bool {
        unsafe { board_io_ffi::board_vm_uno_r4_dac_release(pin) }
    }
    fn i2c_close(&mut self, bus: u8) -> bool {
        unsafe { board_io_ffi::board_vm_uno_r4_i2c_close(bus) }
    }
    fn spi_close(&mut self, bus: u8) -> bool {
        unsafe { board_io_ffi::board_vm_uno_r4_spi_close(bus) }
    }
    fn serial1_release(&mut self) -> bool {
        board_vm_uno_r4_uart::release_serial_pins(pfs_write).is_ok()
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
mod board_io_ffi {
    unsafe extern "C" {
        pub fn board_vm_uno_r4_pwm_write(pin: u8, duty: u16) -> bool;
        pub fn board_vm_uno_r4_adc_read(pin: u8, sample: *mut u16) -> bool;
        pub fn board_vm_uno_r4_dac_write_u12(pin: u8, sample: u16) -> bool;
        pub fn board_vm_uno_r4_i2c_write_u8(bus: u8, address: u16, byte: u8) -> bool;
        pub fn board_vm_uno_r4_i2c_write(
            bus: u8,
            address: u16,
            bytes: *const u8,
            len: usize,
        ) -> bool;
        pub fn board_vm_uno_r4_i2c_read_u8(bus: u8, address: u16, byte: *mut u8) -> bool;
        pub fn board_vm_uno_r4_i2c_read(
            bus: u8,
            address: u16,
            bytes: *mut u8,
            len: usize,
            read_len: *mut usize,
        ) -> bool;
        pub fn board_vm_uno_r4_i2c_transfer(
            bus: u8,
            address: u16,
            write_bytes: *const u8,
            write_len: usize,
            read_bytes: *mut u8,
            read_len: usize,
            actual_read_len: *mut usize,
        ) -> bool;
        pub fn board_vm_uno_r4_pwm_release(pin: u8) -> bool;
        pub fn board_vm_uno_r4_dac_release(pin: u8) -> bool;
        pub fn board_vm_uno_r4_i2c_close(bus: u8) -> bool;
        pub fn board_vm_uno_r4_spi_close(bus: u8) -> bool;
        pub fn board_vm_uno_r4_spi_transfer(
            bus: u8,
            cs_pin: u8,
            write_bytes: *const u8,
            write_len: usize,
            read_bytes: *mut u8,
            read_len: usize,
            actual_read_len: *mut usize,
        ) -> bool;
    }
}
