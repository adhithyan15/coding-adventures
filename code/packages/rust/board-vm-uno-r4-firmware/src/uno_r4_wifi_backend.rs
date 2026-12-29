use arduino_uno_r4_hal::Delay;
use board_vm_ir::CapabilitySet;
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_runtime::ByteBuffer;
use board_vm_runtime::{GpioMode, HalError, Level};
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_uart::BlockingUart;
use board_vm_uno_r4::{Absent, Present, UnoR4Backend, UnoR4Board, UnoR4LedMatrixBackend, Wifi};
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use board_vm_uno_r4::{
    UnoR4AdcBackend, UnoR4BootloaderBackend, UnoR4DacBackend, UnoR4I2cBackend, UnoR4PwmBackend,
    UnoR4SpiBackend, UnoR4UartBackend,
};
use embedded_hal::delay::DelayNs;

use crate::uno_r4_wifi_led::{UnoR4WifiLed, UNO_R4_WIFI_LED_PIN};
use crate::uno_r4_wifi_led_matrix::UnoR4WifiLedMatrix;
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
use crate::uno_r4_wifi_release::{self, UnoR4WifiReleasePort};

pub struct UnoR4WifiLedBackend {
    led: Option<UnoR4WifiLed>,
    matrix: UnoR4WifiLedMatrix,
    delay: Delay,
    now_ms: u32,
}

impl UnoR4WifiLedBackend {
    pub fn new() -> Self {
        Self {
            led: None,
            matrix: UnoR4WifiLedMatrix::new(),
            delay: Delay::new(),
            now_ms: 0,
        }
    }

    pub fn set_led(&mut self, level: Level) {
        let led = self.led.get_or_insert_with(UnoR4WifiLed::configure_output);
        match level {
            Level::Low => led.set_low(),
            Level::High => led.set_high(),
        }
    }

    pub fn pause_ms(&mut self, duration_ms: u32) {
        self.delay.delay_ms(duration_ms);
        self.now_ms = self.now_ms.wrapping_add(duration_ms);
    }

    pub fn blink_pattern(&mut self, pulses: u8, on_ms: u32, off_ms: u32) {
        for _ in 0..pulses {
            self.set_led(Level::High);
            self.pause_ms(on_ms);
            self.set_led(Level::Low);
            self.pause_ms(off_ms);
        }
    }

    pub fn refresh_led_matrix_once(&mut self) {
        self.matrix.refresh_once();
    }
}

impl Default for UnoR4WifiLedBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl UnoR4Backend for UnoR4WifiLedBackend {
    type LedMatrix = Present;
    type Pwm = Absent;
    type Adc = Absent;
    type Dac = Absent;
    type I2c = Absent;
    type Spi = Absent;
    type Uart = Absent;
    type Can = Absent;
    type Rtc = Absent;
    type Watchdog = Absent;
    type Storage = Absent;
    type Tcp = Absent;
    type Udp = Absent;
    type Wifi = Absent;
    type Dns = Absent;
    type Bootloader = Absent;

    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        if pin != UNO_R4_WIFI_LED_PIN || mode != GpioMode::Output {
            return Err(HalError::UnsupportedMode);
        }
        self.led = Some(UnoR4WifiLed::configure_output());
        Ok(())
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        if pin != UNO_R4_WIFI_LED_PIN {
            return Err(HalError::InvalidPin);
        }
        self.set_led(level);
        Ok(())
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        if pin == UNO_R4_WIFI_LED_PIN {
            Ok(Level::Low)
        } else {
            Err(HalError::InvalidPin)
        }
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // This backend drives two things: the LED on D13 and the LED matrix.
    // It configures no other pin (`configure_gpio` refuses them) and offers
    // no PWM, DAC or bus (those slots are `Absent`, so the board refuses
    // their calls and has nothing of theirs to release).
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        if pin == UNO_R4_WIFI_LED_PIN {
            if let Some(led) = self.led.take() {
                led.release();
            }
        }
        Ok(())
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.pause_ms(duration_ms as u32);
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        self.now_ms
    }
}

impl UnoR4LedMatrixBackend for UnoR4WifiLedBackend {
    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.matrix.set_frame(frame);
        Ok(())
    }

    /// Blank the matrix and turn its charlieplexed pins back to inputs.
    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.matrix.clear();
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
                board_vm_uno_r4_uart::UnoR4WifiSerialUart::new()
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
    type LedMatrix = Present;
    type Pwm = Present;
    type Adc = Present;
    type Dac = Present;
    type I2c = Present;
    type Spi = Present;
    type Uart = Present;
    type Can = Absent;
    type Rtc = Absent;
    type Watchdog = Absent;
    type Storage = Absent;
    type Tcp = Absent;
    type Udp = Absent;
    type Wifi = Absent;
    type Dns = Absent;
    type Bootloader = Present;

    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        self.inner.configure_gpio(pin, mode)
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.inner.write_gpio(pin, level)
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        self.inner.read_gpio(pin)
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

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.inner.sleep_ms(duration_ms)
    }

    fn now_ms(&self) -> u32 {
        self.inner.now_ms()
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4LedMatrixBackend for UnoR4WifiPwmBackend {
    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.inner.led_matrix_frame(frame)
    }

    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.inner.release_led_matrix()
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4PwmBackend for UnoR4WifiPwmBackend {
    fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
        if unsafe { board_io_ffi::board_vm_uno_r4_pwm_write(pin, duty) } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::release_pwm(&mut BridgePort, pin)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4AdcBackend for UnoR4WifiPwmBackend {
    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        let mut sample = 0;
        if unsafe { board_io_ffi::board_vm_uno_r4_adc_read(pin, &mut sample) } {
            Ok(sample)
        } else {
            Err(HalError::UnsupportedMode)
        }
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4DacBackend for UnoR4WifiPwmBackend {
    fn write_dac_u12(&mut self, pin: u8, sample: u16) -> Result<(), HalError> {
        if unsafe { board_io_ffi::board_vm_uno_r4_dac_write_u12(pin, sample) } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::release_dac(&mut BridgePort, pin)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4I2cBackend for UnoR4WifiPwmBackend {
    /// Only the header bus: the Qwiic bus is outside the bridge's pin
    /// table, so the Arduino core cannot configure it.
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::open_i2c(bus)
    }

    fn write_i2c_u8(&mut self, bus: u8, address: u16, byte: u8) -> Result<(), HalError> {
        if unsafe { board_io_ffi::board_vm_uno_r4_i2c_write_u8(bus, address, byte) } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn write_i2c(&mut self, bus: u8, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        if unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_write(bus, address, bytes.as_ptr(), bytes.len())
        } {
            Ok(())
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
        let mut byte = 0;
        if unsafe { board_io_ffi::board_vm_uno_r4_i2c_read_u8(bus, address, &mut byte) } {
            Ok(byte)
        } else {
            Err(HalError::UnsupportedMode)
        }
    }

    fn read_i2c(&mut self, bus: u8, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        let mut bytes = [0u8; board_vm_ir::MAX_BYTE_BUFFER_LEN];
        let mut read_len = 0;
        if unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_read(
                bus,
                address,
                bytes.as_mut_ptr(),
                len as usize,
                &mut read_len,
            )
        } {
            ByteBuffer::from_slice(&bytes[..read_len]).map_err(|_| HalError::UnsupportedMode)
        } else {
            Err(HalError::UnsupportedMode)
        }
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
        if unsafe {
            board_io_ffi::board_vm_uno_r4_i2c_transfer(
                bus,
                address,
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

    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::close_i2c(&mut BridgePort, bus)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4SpiBackend for UnoR4WifiPwmBackend {
    fn open_spi(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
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

    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        uno_r4_wifi_release::close_spi(&mut BridgePort, bus)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4UartBackend for UnoR4WifiPwmBackend {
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

    /// Drop the UART handle, then stop SCI9 and undrive D22 and D23.
    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        if bus == board_vm_uno_r4::UNO_R4_WIFI_D22_D23_UART_BUS.bus {
            self.uart = None;
        }
        uno_r4_wifi_release::close_uart(&mut BridgePort, bus)
    }
}

#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
impl UnoR4BootloaderBackend for UnoR4WifiPwmBackend {
    fn reboot_to_bootloader(&mut self) -> Result<(), HalError> {
        board_vm_uno_r4_usb_cdc::reboot_to_bootloader()
    }
}

/// What each firmware backend advertises on the WiFi board, checked when the
/// firmware is compiled: the set is computed from the backend's type, so a
/// changed slot stops the build here instead of changing `CAPS_REPORT`.
///
/// Every field is named, so a new capability has to be decided here too.
const fn advertises(set: CapabilitySet, drives_peripherals: bool) -> bool {
    let CapabilitySet {
        gpio_digital,
        time,
        pwm,
        adc,
        dac,
        i2c,
        spi,
        uart,
        led_matrix,
        can,
        rtc,
        watchdog,
        storage,
        network_tcp,
        network_udp,
        network_wifi,
        network_dns,
    } = set;
    gpio_digital
        && time
        && led_matrix
        && pwm == drives_peripherals
        && adc == drives_peripherals
        && dac == drives_peripherals
        && i2c == drives_peripherals
        && spi == drives_peripherals
        && uart == drives_peripherals
        && !can
        && !rtc
        && !watchdog
        && !storage
        && !network_tcp
        && !network_udp
        && !network_wifi
        && !network_dns
}

const _: () = assert!(advertises(
    UnoR4Board::<Wifi, UnoR4WifiLedBackend>::CAPABILITIES,
    false
));
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
const _: () = assert!(advertises(
    UnoR4Board::<Wifi, UnoR4WifiPwmBackend>::CAPABILITIES,
    true
));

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
        board_vm_uno_r4_uart::release_serial_pins().is_ok()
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
