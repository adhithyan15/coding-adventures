#![no_std]

mod backend;
mod line_board;

pub use backend::{
    Absent, AdcSlot, Esp32AdcBackend, Esp32Backend, Esp32I2cBackend, Esp32PwmBackend, I2cSlot,
    Present, PwmSlot,
};
pub use line_board::{
    DevKitV1, DevKitV1Released, Esp32RxRing, ESP32_RX_BUFFER_BYTES, ESP32_WIRE_FRAME_BYTES,
};

use board_vm_device::{
    BoardVmDevice, DeviceDescriptor, BLINK_MVP_CAPABILITIES, BLINK_MVP_WITH_ADC_CAPABILITIES,
    BLINK_MVP_WITH_I2C_ADC_CAPABILITIES, BLINK_MVP_WITH_I2C_CAPABILITIES,
    BLINK_MVP_WITH_I2C_PWM_ADC_CAPABILITIES, BLINK_MVP_WITH_I2C_PWM_CAPABILITIES,
    BLINK_MVP_WITH_PWM_AND_ADC_CAPABILITIES, BLINK_MVP_WITH_PWM_CAPABILITIES,
    DEFAULT_MAX_FRAME_PAYLOAD,
};
use board_vm_ir::{Feature, FeatureSet};
use board_vm_runtime::{BoardHal, BusKind, BusLines, ByteBuffer, GpioMode, HalError, Level};

pub const ESP32_CLOCK_HZ: u32 = 240_000_000;
pub const ESP32_FLASH_BYTES: u32 = 4 * 1024 * 1024;
pub const ESP32_SRAM_BYTES: u32 = 520 * 1024;
pub const ESP32_OPERATING_VOLTAGE_MV: u16 = 3300;
pub const ESP32_DEVKIT_V1_ONBOARD_LED_PIN: u8 = 2;
pub const ESP32_VM_RUNTIME_ID: &str = "board-vm-esp32";
pub const ESP32_VM_MAX_PROGRAM_BYTES: usize = 8192;
pub const ESP32_VM_MAX_STACK_VALUES: usize = 32;
pub const ESP32_VM_MAX_HANDLES: usize = 16;

pub type Esp32Device<B> = BoardVmDevice<
    'static,
    Esp32Board<B>,
    ESP32_VM_MAX_PROGRAM_BYTES,
    ESP32_VM_MAX_STACK_VALUES,
    ESP32_VM_MAX_HANDLES,
>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Esp32Variant {
    DevKitV1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetDescriptor {
    pub board_id: &'static str,
    pub display_name: &'static str,
    pub variant: Esp32Variant,
    pub module: &'static str,
    pub mcu: &'static str,
    pub core: &'static str,
    pub isa: &'static str,
    pub rust_target: &'static str,
    pub clock_hz: u32,
    pub flash_bytes: u32,
    pub sram_bytes: u32,
    pub operating_voltage_mv: u16,
    pub onboard_led_pin: Option<u8>,
    pub supports_wifi: bool,
    pub supports_bluetooth: bool,
    pub digital_pins: &'static [DigitalPinDescriptor],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigitalPinDescriptor {
    pub gpio: u8,
    pub label: &'static str,
    pub supports_input: bool,
    pub supports_output: bool,
    pub supports_pullup: bool,
    pub supports_pulldown: bool,
    pub supports_adc: bool,
    /// Every pin that can drive can carry an LEDC PWM signal.
    pub supports_pwm: bool,
    pub supports_touch: bool,
    pub boot_strap: bool,
    pub notes: &'static str,
}

impl DigitalPinDescriptor {
    /// Whether a program can use this pin at all. A pin with no use is never
    /// handed to the backend.
    pub const fn has_use(self) -> bool {
        self.supports_input || self.supports_output || self.supports_adc
    }

    pub const fn supports_mode(self, mode: GpioMode) -> bool {
        match mode {
            GpioMode::Input => self.supports_input,
            GpioMode::Output => self.supports_output,
            GpioMode::InputPullup => self.supports_input && self.supports_pullup,
            GpioMode::InputPulldown => self.supports_input && self.supports_pulldown,
        }
    }
}

/// The DevKit V1's pins (BVM28, "Pin table").
///
/// | GPIO | modes | why |
/// | --- | --- | --- |
/// | 4, 13, 14, 16-19, 23, 25-27 | in, out, pulls, PWM | |
/// | 21, 22 | the same, and I2C bus 0 | one owner at a time |
/// | 32, 33 | the same, and ADC | ADC1 |
/// | 34, 35 | input, ADC | no output, no internal pulls |
/// | 36, 39 | ADC | the SAR ADC glitches their digital input |
/// | 2 | output, PWM | the LED; a strapping pin, so never an input or pulled |
/// | 0, 5, 12, 15 | none | strapping pins |
/// | 1, 3 | none | UART0, the host link |
/// | 6-11 | none | the module's flash |
///
/// ADC is offered on ADC1 only: ADC2 cannot be read while Wi-Fi runs, and
/// one table serves images with and without a radio.
pub const ESP32_DEVKIT_V1_DIGITAL_PINS: [DigitalPinDescriptor; 30] = [
    pin(
        0,
        "GPIO0/BOOT",
        "strapping pin: no mode, so no program can disturb how the module boots",
    )
    .strap(),
    pin(
        1,
        "GPIO1/TX0",
        "UART0 transmit; the Board VM host link and flashing console; reserved",
    ),
    pin(
        2,
        "GPIO2/LED",
        "on-board LED; output only: a strapping pin, which must be low or floating at boot",
    )
    .output()
    .strap(),
    pin(
        3,
        "GPIO3/RX0",
        "UART0 receive; the Board VM host link and flashing console; reserved",
    ),
    pin(4, "GPIO4", "GPIO / touch-capable")
        .input()
        .pulls()
        .output()
        .touch(),
    pin(
        5,
        "GPIO5",
        "strapping pin: no mode, so no program can disturb how the module boots",
    )
    .strap(),
    pin(
        12,
        "GPIO12",
        "strapping pin: no mode; an external pull-up here at reset stops the module booting",
    )
    .strap(),
    pin(13, "GPIO13", "touch; ADC2 is not offered")
        .input()
        .pulls()
        .output()
        .touch(),
    pin(
        14,
        "GPIO14",
        "touch; ADC2 is not offered; toggles briefly during boot; unfit for a power load",
    )
    .input()
    .pulls()
    .output()
    .touch(),
    pin(
        15,
        "GPIO15",
        "strapping pin: no mode, so no program can disturb how the module boots",
    )
    .strap(),
    pin(16, "GPIO16", "GPIO").input().pulls().output(),
    pin(17, "GPIO17", "GPIO").input().pulls().output(),
    pin(18, "GPIO18/SCK", "common SPI clock")
        .input()
        .pulls()
        .output(),
    pin(19, "GPIO19/MISO", "common SPI input")
        .input()
        .pulls()
        .output(),
    pin(21, "GPIO21/SDA", "common I2C SDA")
        .input()
        .pulls()
        .output(),
    pin(22, "GPIO22/SCL", "common I2C SCL")
        .input()
        .pulls()
        .output(),
    pin(23, "GPIO23/MOSI", "common SPI output")
        .input()
        .pulls()
        .output(),
    pin(25, "GPIO25/DAC1", "DAC1; ADC2 is not offered")
        .input()
        .pulls()
        .output(),
    pin(26, "GPIO26/DAC2", "DAC2; ADC2 is not offered")
        .input()
        .pulls()
        .output(),
    pin(27, "GPIO27", "touch; ADC2 is not offered")
        .input()
        .pulls()
        .output()
        .touch(),
    pin(32, "GPIO32", "ADC1 / touch")
        .input()
        .pulls()
        .output()
        .adc()
        .touch(),
    pin(33, "GPIO33", "ADC1 / touch")
        .input()
        .pulls()
        .output()
        .adc()
        .touch(),
    pin(34, "GPIO34/ADC1", "input-only; no internal pulls; ADC1")
        .input()
        .adc(),
    pin(35, "GPIO35/ADC1", "input-only; no internal pulls; ADC1")
        .input()
        .adc(),
    pin(
        36,
        "GPIO36/VP",
        "ADC only: the SAR ADC glitches its digital input (chip erratum)",
    )
    .adc(),
    pin(
        39,
        "GPIO39/VN",
        "ADC only: the SAR ADC glitches its digital input (chip erratum)",
    )
    .adc(),
    pin(6, "GPIO6/FLASH", "reserved for module flash"),
    pin(7, "GPIO7/FLASH", "reserved for module flash"),
    pin(8, "GPIO8/FLASH", "reserved for module flash"),
    pin(11, "GPIO11/FLASH", "reserved for module flash"),
];

/// How many pin numbers the DevKit V1's pin table spans: its highest GPIO
/// number plus one (GPIO39, so 40). BVM22 calls this `PIN_COUNT`.
///
/// It is a compile-time constant computed from the table itself, so the two
/// cannot disagree. The runtime sizes the record of pins a program has driven
/// by it (5 bytes for 40 pins), and refuses a `pwm.write` or `dac.write_u12`
/// on a pin at or beyond it before the HAL is asked. Not every number below
/// it is a pin (GPIO20 and GPIO24 do not exist, GPIO6 to 11 are reserved for
/// the flash): the HAL's own table check refuses those.
pub const ESP32_DEVKIT_V1_PIN_COUNT: u16 = pin_count(&ESP32_DEVKIT_V1_DIGITAL_PINS);

/// Highest pin number in `pins` plus one, refused at compile time above 256
/// (the runtime's driven-pin record has room for 256 pins).
const fn pin_count(pins: &[DigitalPinDescriptor]) -> u16 {
    let mut count = 0u16;
    let mut index = 0;
    while index < pins.len() {
        let next = pins[index].gpio as u16 + 1;
        if next > count {
            count = next;
        }
        index += 1;
    }
    assert!(count <= 256, "PIN_COUNT is at most 256");
    count
}

pub const ESP32_DEVKIT_V1: TargetDescriptor = TargetDescriptor {
    board_id: "esp32-devkit-v1",
    display_name: "ESP32 DevKit V1 / ESP32-WROOM-32",
    variant: Esp32Variant::DevKitV1,
    module: "ESP32-WROOM-32",
    mcu: "Espressif ESP32",
    core: "Dual-core Xtensa LX6",
    isa: "Xtensa LX6",
    rust_target: "xtensa-esp32-none-elf",
    clock_hz: ESP32_CLOCK_HZ,
    flash_bytes: ESP32_FLASH_BYTES,
    sram_bytes: ESP32_SRAM_BYTES,
    operating_voltage_mv: ESP32_OPERATING_VOLTAGE_MV,
    onboard_led_pin: Some(ESP32_DEVKIT_V1_ONBOARD_LED_PIN),
    supports_wifi: true,
    supports_bluetooth: true,
    digital_pins: &ESP32_DEVKIT_V1_DIGITAL_PINS,
};

/// One I²C bus and the pins it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cBusDescriptor {
    pub bus: u8,
    pub name: &'static str,
    pub sda_pin: u8,
    pub scl_pin: u8,
}

/// The most bytes one I2C transfer moves in each direction.
pub const ESP32_I2C_MAX_TRANSFER_BYTES: usize = board_vm_ir::MAX_BYTE_BUFFER_LEN;

pub const ESP32_DEVKIT_V1_I2C_BUSES: [I2cBusDescriptor; 1] = [I2cBusDescriptor {
    bus: 0,
    name: "I2C0",
    sda_pin: 21,
    scl_pin: 22,
}];

/// The pins the live image's link uses: UART0, the DevKit's USB-to-serial
/// console. The table gives them no mode, so no program can open them and
/// the fault-stop hook (which undrives only pins with a mode) leaves them
/// alone: a board that stopped itself can still answer the host (BVM22,
/// "Transport pins have no mode"). Checked when the crate compiles.
pub const ESP32_DEVKIT_V1_TRANSPORT_PINS: [u8; 2] = [1, 3];

const _: () = {
    let mut index = 0;
    while index < ESP32_DEVKIT_V1_DIGITAL_PINS.len() {
        let pin = ESP32_DEVKIT_V1_DIGITAL_PINS[index];
        let mut transport = 0;
        while transport < ESP32_DEVKIT_V1_TRANSPORT_PINS.len() {
            if ESP32_DEVKIT_V1_TRANSPORT_PINS[transport] == pin.gpio {
                assert!(!pin.has_use(), "a transport pin has a use");
            }
            transport += 1;
        }
        index += 1;
    }
};

/// The Board VM HAL for an ESP32 DevKit V1, over a backend that owns the
/// chip's registers.
///
/// It holds no target descriptor of its own. Every pin check reads
/// [`ESP32_DEVKIT_V1_DIGITAL_PINS`], this crate's compile-time table, the
/// same table the host's tables are built from (BVM22, "The HAL checks every
/// pin and bus"). A table passed in at run time could say anything; a
/// constant cannot.
pub struct Esp32Board<B>
where
    B: Esp32Backend,
{
    backend: B,
}

impl<B> Esp32Board<B>
where
    B: Esp32Backend,
{
    /// A `const fn`, so a firmware image can lay the board out in a `static`.
    pub const fn devkit_v1(backend: B) -> Self {
        Self { backend }
    }

    pub fn target(&self) -> &'static TargetDescriptor {
        &ESP32_DEVKIT_V1
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn into_device(self, board_nonce: u32) -> Esp32Device<B> {
        let descriptor = esp32_device_descriptor_for_features(
            &ESP32_DEVKIT_V1,
            board_nonce,
            <Self as BoardHal>::FEATURES,
        );
        BoardVmDevice::new(descriptor, self)
    }

    /// An open that fails returns no token, so the runtime can never close
    /// it: each open releases what it may have attached before it returns the
    /// error (BVM22, "a failing open leaves nothing attached"). If that
    /// release fails too, something may be driven that nothing records: stop
    /// every pin and report a board fault.
    fn failed_open(&mut self, error: HalError, released: Result<(), HalError>) -> HalError {
        if released.is_err() {
            self.fault_stop();
            return HalError::BoardFault;
        }
        error
    }
}

impl<B> BoardHal for Esp32Board<B>
where
    B: Esp32Backend,
{
    /// GPIO and time on every image; I²C, ADC and PWM when the backend's
    /// slot is [`Present`].
    const FEATURES: FeatureSet = {
        let mut set = FeatureSet::blink_mvp();
        if <B::I2c as I2cSlot<B>>::PRESENT {
            set = set.with(Feature::I2c);
        }
        if <B::Adc as AdcSlot<B>>::PRESENT {
            set = set.with(Feature::Adc);
        }
        if <B::Pwm as PwmSlot<B>>::PRESENT {
            set = set.with(Feature::Pwm);
        }
        set
    };

    // Every method below that takes a pin, or a token that stands for one,
    // checks it against the pin table before the backend hears of it:
    //
    // | call                 | refused with      | when                           |
    // |----------------------|-------------------|--------------------------------|
    // | `gpio_open`          | `InvalidPin`      | no such pin in the table       |
    // |                      | `UnsupportedMode` | the pin does not offer the mode |
    // | `gpio_write`, `read` | `InvalidPin`      | the token is not a pin number  |
    // |                      | `UnsupportedMode` | the pin cannot drive / read    |
    // | `pwm_write`,         | `InvalidPin`      | no such pin                    |
    // | `adc_read`           | `UnsupportedMode` | the pin does not offer it      |
    // | `i2c_open`, I2C by   | `InvalidPin`      | no such bus, or an address     |
    // | token                |                   | above `0x7f`                   |
    //
    // A token is never masked: a token the board did not issue is refused,
    // not read as whichever pin or bus its low bits name. An absent feature
    // answers `UnsupportedMode` from its slot, after these checks.
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let pin = normalize_digital_pin(pin, mode)?;
        if let Err(error) = self.backend.configure_gpio(pin, mode) {
            let released = self.backend.release_gpio(pin);
            return Err(self.failed_open(error, released));
        }
        Ok(pin as u32)
    }

    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        let descriptor = token_pin(token)?;
        if !descriptor.supports_output {
            return Err(HalError::UnsupportedMode);
        }
        self.backend.write_gpio(descriptor.gpio, level)
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let descriptor = token_pin(token)?;
        if !descriptor.supports_input {
            return Err(HalError::UnsupportedMode);
        }
        self.backend.read_gpio(descriptor.gpio)
    }

    /// Undrive the pin. It was once a no-op, which left a closed output
    /// driving its last level through `STOP` and `RESET_VM`. A pin with no
    /// mode (a flash pin, a transport pin) was never opened: closing it is
    /// `Ok` and touches nothing, since touching would disturb the flash or
    /// the host link.
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        let descriptor = token_pin(token)?;
        if !descriptor.has_use() {
            return Ok(());
        }
        self.backend.release_gpio(descriptor.gpio)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.backend.sleep_ms(duration_ms)
    }

    fn now_ms(&self) -> u32 {
        self.backend.now_ms()
    }

    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
        let pin = normalize_pwm_pin(pin)?;
        <B::Pwm>::write_pwm(&mut self.backend, pin, duty)
    }

    fn adc_read(&mut self, pin: u16) -> Result<u16, HalError> {
        let pin = normalize_adc_pin(pin)?;
        <B::Adc>::read_adc(&mut self.backend, pin)
    }

    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        let bus = i2c_bus(bus)?.bus;
        if let Err(error) = <B::I2c>::open_i2c(&mut self.backend, bus) {
            let released = <B::I2c>::close_i2c(&mut self.backend, bus);
            return Err(self.failed_open(error, released));
        }
        Ok(u32::from(bus))
    }

    fn i2c_write_u8(&mut self, token: u32, address: u16, byte: u8) -> Result<(), HalError> {
        let bus = token_i2c_bus(token)?;
        check_i2c_address(address)?;
        <B::I2c>::write_i2c_u8(&mut self.backend, bus, address, byte)
    }

    fn i2c_write(&mut self, token: u32, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        let bus = token_i2c_bus(token)?;
        check_i2c_address(address)?;
        check_i2c_length(bytes.len())?;
        <B::I2c>::write_i2c(&mut self.backend, bus, address, bytes)
    }

    fn i2c_read_u8(&mut self, token: u32, address: u16) -> Result<u8, HalError> {
        let bus = token_i2c_bus(token)?;
        check_i2c_address(address)?;
        <B::I2c>::read_i2c_u8(&mut self.backend, bus, address)
    }

    fn i2c_read(&mut self, token: u32, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        let bus = token_i2c_bus(token)?;
        check_i2c_address(address)?;
        check_i2c_length(usize::from(len))?;
        <B::I2c>::read_i2c(&mut self.backend, bus, address, len)
    }

    fn i2c_transfer(
        &mut self,
        token: u32,
        address: u16,
        write_bytes: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let bus = token_i2c_bus(token)?;
        check_i2c_address(address)?;
        check_i2c_length(write_bytes.len())?;
        check_i2c_length(usize::from(read_len))?;
        <B::I2c>::transfer_i2c(&mut self.backend, bus, address, write_bytes, read_len)
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // The runtime calls these from `release_all`. The trait gives them no
    // defaults, so every port states what each one does; a later step
    // generates the arms from the `features!` set.
    //
    // PWM and I²C release through their slots, so an image without the
    // feature answers `Ok` and touches nothing. DAC, the LED matrix, SPI,
    // UART and CAN are offered by no ESP32 image, so their releases have
    // nothing to undo. (The runtime may call `pwm_release` for a pin whose
    // `pwm_write` it recorded and the HAL then refused.)
    const PIN_COUNT: u16 = ESP32_DEVKIT_V1_PIN_COUNT;

    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        match normalize_pwm_pin(pin) {
            Ok(pin) => <B::Pwm>::release_pwm(&mut self.backend, pin),
            Err(_) => Ok(()),
        }
    }

    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }

    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        let bus = token_i2c_bus(token)?;
        <B::I2c>::close_i2c(&mut self.backend, bus)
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

    /// Undrive every pin a program could use: each pin in the table that
    /// has a use, then each PWM channel, then each bus. Pins with no mode
    /// (flash, transport, strapping) are never touched. A release that fails
    /// is left, the rest are still attempted, and the answer is `false`.
    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for descriptor in ESP32_DEVKIT_V1_DIGITAL_PINS.iter() {
            if descriptor.has_use() {
                all_released &= self.backend.release_gpio(descriptor.gpio).is_ok();
            }
        }
        for descriptor in ESP32_DEVKIT_V1_DIGITAL_PINS.iter() {
            if descriptor.supports_pwm {
                all_released &= <B::Pwm>::release_pwm(&mut self.backend, descriptor.gpio).is_ok();
            }
        }
        for bus in ESP32_DEVKIT_V1_I2C_BUSES.iter() {
            all_released &= <B::I2c>::close_i2c(&mut self.backend, bus.bus).is_ok();
        }
        all_released
    }

    /// SDA and SCL of each I²C bus, so the runtime keeps one owner per pin
    /// (BVM22): a GPIO handle on GPIO21 while bus 0 is open is refused, and
    /// so is the reverse.
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
        match (kind, i2c_bus(bus)) {
            (BusKind::I2c, Ok(found)) => {
                BusLines::new(&[u16::from(found.sda_pin), u16::from(found.scl_pin)])
            }
            _ => BusLines::NONE,
        }
    }
}

/// The pin a GPIO token stands for. The runtime hands back the token
/// `gpio_open` returned, which is the pin number; it is narrowed with a
/// checked conversion (a token above `u16::MAX` is no pin, not pin
/// `token % 65536`) and looked up in the table again.
fn token_pin(token: u32) -> Result<&'static DigitalPinDescriptor, HalError> {
    let pin = u16::try_from(token).map_err(|_| HalError::InvalidPin)?;
    digital_pin(pin).ok_or(HalError::InvalidPin)
}

/// The I²C bus numbered `bus`, or `InvalidPin`.
fn i2c_bus(bus: u16) -> Result<&'static I2cBusDescriptor, HalError> {
    ESP32_DEVKIT_V1_I2C_BUSES
        .iter()
        .find(|descriptor| u16::from(descriptor.bus) == bus)
        .ok_or(HalError::InvalidPin)
}

/// The bus an I²C token stands for: the bus number, narrowed exactly.
fn token_i2c_bus(token: u32) -> Result<u8, HalError> {
    let bus = u16::try_from(token).map_err(|_| HalError::InvalidPin)?;
    Ok(i2c_bus(bus)?.bus)
}

fn check_i2c_address(address: u16) -> Result<(), HalError> {
    if address <= 0x7f {
        Ok(())
    } else {
        Err(HalError::InvalidPin)
    }
}

/// A transfer longer than a `bytes` value holds is refused before the bus is
/// touched, so every transfer's time has a bound (BVM28, "I2C: the bound").
fn check_i2c_length(len: usize) -> Result<(), HalError> {
    if len <= ESP32_I2C_MAX_TRANSFER_BYTES {
        Ok(())
    } else {
        Err(HalError::UnsupportedMode)
    }
}

fn normalize_pwm_pin(pin: u16) -> Result<u8, HalError> {
    let descriptor = digital_pin(pin).ok_or(HalError::InvalidPin)?;
    if descriptor.supports_pwm {
        Ok(descriptor.gpio)
    } else {
        Err(HalError::UnsupportedMode)
    }
}

fn normalize_adc_pin(pin: u16) -> Result<u8, HalError> {
    let descriptor = digital_pin(pin).ok_or(HalError::InvalidPin)?;
    if descriptor.supports_adc {
        Ok(descriptor.gpio)
    } else {
        Err(HalError::UnsupportedMode)
    }
}

/// The DevKit V1 pin numbered `pin`, from the compile-time table.
pub fn digital_pin(pin: u16) -> Option<&'static DigitalPinDescriptor> {
    ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .find(|descriptor| descriptor.gpio as u16 == pin)
}

pub fn is_valid_digital_pin(pin: u16, mode: GpioMode) -> bool {
    digital_pin(pin)
        .map(|descriptor| descriptor.supports_mode(mode))
        .unwrap_or(false)
}

/// The descriptor of a GPIO-and-time image.
pub const fn esp32_device_descriptor(
    target: &'static TargetDescriptor,
    board_nonce: u32,
) -> DeviceDescriptor<'static> {
    esp32_device_descriptor_for_features(target, board_nonce, FeatureSet::blink_mvp())
}

/// The descriptor for an image with `features`: a board advertises only what
/// its HAL runs. Every table starts with the GPIO and time calls, so a set
/// without them is refused at compile time where the call is `const`.
pub const fn esp32_device_descriptor_for_features(
    target: &'static TargetDescriptor,
    board_nonce: u32,
    features: FeatureSet,
) -> DeviceDescriptor<'static> {
    assert!(
        features.contains(Feature::Gpio) && features.contains(Feature::Time),
        "an ESP32 descriptor needs gpio and time"
    );
    let capabilities: &'static [_] = match (
        features.contains(Feature::I2c),
        features.contains(Feature::Pwm),
        features.contains(Feature::Adc),
    ) {
        (false, false, false) => &BLINK_MVP_CAPABILITIES,
        (false, true, false) => &BLINK_MVP_WITH_PWM_CAPABILITIES,
        (false, false, true) => &BLINK_MVP_WITH_ADC_CAPABILITIES,
        (false, true, true) => &BLINK_MVP_WITH_PWM_AND_ADC_CAPABILITIES,
        (true, false, false) => &BLINK_MVP_WITH_I2C_CAPABILITIES,
        (true, true, false) => &BLINK_MVP_WITH_I2C_PWM_CAPABILITIES,
        (true, false, true) => &BLINK_MVP_WITH_I2C_ADC_CAPABILITIES,
        (true, true, true) => &BLINK_MVP_WITH_I2C_PWM_ADC_CAPABILITIES,
    };
    DeviceDescriptor {
        board_id: target.board_id,
        runtime_id: ESP32_VM_RUNTIME_ID,
        board_nonce,
        max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
        supports_store_program: false,
        capabilities,
    }
}

pub fn devkit_v1_device<B>(backend: B, board_nonce: u32) -> Esp32Device<B>
where
    B: Esp32Backend,
{
    Esp32Board::devkit_v1(backend).into_device(board_nonce)
}

// One row of the pin table: a pin with no use, then each use it has, named.
// Eight positional booleans once stood here, and a wrong one was invisible.
const fn pin(gpio: u8, label: &'static str, notes: &'static str) -> DigitalPinDescriptor {
    DigitalPinDescriptor {
        gpio,
        label,
        supports_input: false,
        supports_output: false,
        supports_pullup: false,
        supports_pulldown: false,
        supports_adc: false,
        supports_pwm: false,
        supports_touch: false,
        boot_strap: false,
        notes,
    }
}

impl DigitalPinDescriptor {
    const fn input(mut self) -> Self {
        self.supports_input = true;
        self
    }

    /// Both internal pulls.
    const fn pulls(mut self) -> Self {
        self.supports_pullup = true;
        self.supports_pulldown = true;
        self
    }

    /// Every pin that can drive can carry an LEDC PWM signal.
    const fn output(mut self) -> Self {
        self.supports_output = true;
        self.supports_pwm = true;
        self
    }

    const fn adc(mut self) -> Self {
        self.supports_adc = true;
        self
    }

    const fn touch(mut self) -> Self {
        self.supports_touch = true;
        self
    }

    /// Sampled at reset.
    const fn strap(mut self) -> Self {
        self.boot_strap = true;
        self
    }
}

fn normalize_digital_pin(pin: u16, mode: GpioMode) -> Result<u8, HalError> {
    let descriptor = digital_pin(pin).ok_or(HalError::InvalidPin)?;
    if descriptor.supports_mode(mode) {
        Ok(descriptor.gpio)
    } else {
        Err(HalError::UnsupportedMode)
    }
}

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_host::{write_blink_module, BlinkProgram, BLINK_MODULE_LEN};
    use board_vm_ir::parse_module;
    use board_vm_runtime::{RunStatus, Runtime};
    use std::vec;
    use std::vec::Vec;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Event {
        Configure(u8, GpioMode),
        Write(u8, Level),
        Sleep(u16),
        Release(u8),
    }

    struct FakeBackend {
        events: Vec<Event>,
        now_ms: u32,
    }

    impl FakeBackend {
        fn new() -> Self {
            Self {
                events: Vec::new(),
                now_ms: 0,
            }
        }
    }

    impl Esp32Backend for FakeBackend {
        type I2c = Absent;
        type Adc = Absent;
        type Pwm = Absent;

        fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
            self.events.push(Event::Configure(pin, mode));
            Ok(())
        }

        fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
            self.events.push(Event::Write(pin, level));
            Ok(())
        }

        fn read_gpio(&mut self, _pin: u8) -> Result<Level, HalError> {
            Ok(Level::Low)
        }

        fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
            self.now_ms += duration_ms as u32;
            self.events.push(Event::Sleep(duration_ms));
            Ok(())
        }

        fn now_ms(&self) -> u32 {
            self.now_ms
        }

        fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
            self.events.push(Event::Release(pin));
            Ok(())
        }
    }

    /// The table the board sends lists exactly the calls its HAL runs.
    #[test]
    fn the_descriptor_table_lists_exactly_the_calls_the_hal_runs() {
        assert!(board_vm_device::table_lists_exactly(
            esp32_device_descriptor(&ESP32_DEVKIT_V1, 0).capabilities,
            <Esp32Board<FakeBackend> as BoardHal>::FEATURES,
        ));
    }

    // This test deliberately pins fields of the compile-time `ESP32_DEVKIT_V1`
    // descriptor constant, so `assert!` on a const-evaluable bool is intentional.
    #[allow(clippy::assertions_on_constants)]
    #[test]
    fn descriptor_targets_xtensa_esp32() {
        assert_eq!(ESP32_DEVKIT_V1.core, "Dual-core Xtensa LX6");
        assert_eq!(ESP32_DEVKIT_V1.rust_target, "xtensa-esp32-none-elf");
        assert_eq!(ESP32_DEVKIT_V1.clock_hz, 240_000_000);
        assert_eq!(ESP32_DEVKIT_V1.operating_voltage_mv, 3300);
        assert!(ESP32_DEVKIT_V1.supports_wifi);
    }

    #[test]
    fn knows_common_gpio2_led_pin() {
        let gpio2 = digital_pin(2).unwrap();
        assert_eq!(gpio2.label, "GPIO2/LED");
        assert!(gpio2.supports_output);
        assert_eq!(ESP32_DEVKIT_V1.onboard_led_pin, Some(2));
    }

    /// The ESP32 samples five strapping pins at reset: GPIO0, GPIO2, GPIO5,
    /// GPIO12 (MTDI) and GPIO15 (MTDO), per the ESP32 Series Datasheet's
    /// "Strapping Pins" section. GPIO4 is not one; the table once said it
    /// was.
    #[test]
    fn boot_strap_flags_are_exactly_the_five_strapping_pins() {
        let mut strapping: Vec<u8> = ESP32_DEVKIT_V1_DIGITAL_PINS
            .iter()
            .filter(|descriptor| descriptor.boot_strap)
            .map(|descriptor| descriptor.gpio)
            .collect();
        strapping.sort_unstable();
        assert_eq!(strapping, [0, 2, 5, 12, 15]);
    }

    #[test]
    fn rejects_flash_reserved_and_input_only_output_modes() {
        assert_eq!(
            normalize_digital_pin(6, GpioMode::Input),
            Err(HalError::UnsupportedMode)
        );
        assert_eq!(
            normalize_digital_pin(34, GpioMode::Output),
            Err(HalError::UnsupportedMode)
        );
        assert_eq!(
            normalize_digital_pin(99, GpioMode::Input),
            Err(HalError::InvalidPin)
        );
    }

    #[test]
    fn blink_runs_through_abstract_esp32_backend() {
        let board = Esp32Board::devkit_v1(FakeBackend::new());
        let mut runtime: Runtime<_, 8, 4> = Runtime::new(board);
        let mut module = [0u8; BLINK_MODULE_LEN];
        let len = write_blink_module(
            BlinkProgram {
                pin: ESP32_DEVKIT_V1_ONBOARD_LED_PIN,
                high_ms: 100,
                low_ms: 100,
                max_stack: 4,
            },
            &mut module,
        )
        .unwrap();
        let module = parse_module(&module[..len]).unwrap();
        let report = runtime.run_module(&module, 13).unwrap();

        // The foreground budget stop ends the run and undrives the pin.
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(
            runtime.hal().backend().events,
            vec![
                Event::Configure(2, GpioMode::Output),
                Event::Write(2, Level::High),
                Event::Sleep(100),
                Event::Write(2, Level::Low),
                Event::Sleep(100),
                Event::Release(2),
            ]
        );
    }

    #[test]
    fn maps_target_metadata_to_device_descriptor() {
        let descriptor = esp32_device_descriptor(&ESP32_DEVKIT_V1, 0xE532_0001);

        assert_eq!(descriptor.board_id, ESP32_DEVKIT_V1.board_id);
        assert_eq!(descriptor.runtime_id, ESP32_VM_RUNTIME_ID);
        assert_eq!(descriptor.board_nonce, 0xE532_0001);
        assert_eq!(descriptor.max_frame_payload, DEFAULT_MAX_FRAME_PAYLOAD);
        assert_eq!(descriptor.capabilities.len(), BLINK_MVP_CAPABILITIES.len());
    }
    // ## The `const fn`s, run again at run time
    //
    // The tables, counts and descriptors are built at compile time, where no
    // test sees the code run. Each is built again here and compared.

    #[test]
    fn the_pin_count_is_one_past_the_highest_pin() {
        let table = core::hint::black_box(&ESP32_DEVKIT_V1_DIGITAL_PINS);
        assert_eq!(pin_count(table), 40);
        assert_eq!(pin_count(table), ESP32_DEVKIT_V1_PIN_COUNT);
        assert_eq!(pin_count(&[]), 0);
    }

    #[test]
    fn a_row_has_exactly_the_uses_it_names() {
        let uses = |row: DigitalPinDescriptor| {
            [
                row.supports_input,
                row.supports_output,
                row.supports_pullup,
                row.supports_pulldown,
                row.supports_adc,
                row.supports_pwm,
                row.supports_touch,
                row.boot_strap,
            ]
        };
        let bare = || core::hint::black_box(pin(9, "label", "notes"));
        assert_eq!(
            (bare().gpio, bare().label, bare().notes),
            (9, "label", "notes")
        );
        let (t, f) = (true, false);
        assert_eq!(uses(bare()), [f, f, f, f, f, f, f, f]);
        assert_eq!(uses(bare().input()), [t, f, f, f, f, f, f, f]);
        assert_eq!(uses(bare().output()), [f, t, f, f, f, t, f, f]);
        assert_eq!(uses(bare().pulls()), [f, f, t, t, f, f, f, f]);
        assert_eq!(uses(bare().adc()), [f, f, f, f, t, f, f, f]);
        assert_eq!(uses(bare().touch()), [f, f, f, f, f, f, t, f]);
        assert_eq!(uses(bare().strap()), [f, f, f, f, f, f, f, t]);
    }

    /// Every feature set the board can have, each with its own table.
    #[test]
    fn each_feature_set_lists_exactly_its_calls() {
        for bits in 0..8 {
            let mut set = FeatureSet::blink_mvp();
            for (bit, feature) in [Feature::I2c, Feature::Adc, Feature::Pwm]
                .into_iter()
                .enumerate()
            {
                if bits & (1 << bit) != 0 {
                    set = set.with(feature);
                }
            }
            let descriptor = esp32_device_descriptor_for_features(&ESP32_DEVKIT_V1, 5, set);
            assert_eq!(descriptor.board_nonce, 5);
            assert!(
                board_vm_device::table_lists_exactly(descriptor.capabilities, set),
                "{bits:03b}"
            );
        }
        assert!(board_vm_device::table_lists_exactly(
            esp32_device_descriptor(&ESP32_DEVKIT_V1, 5).capabilities,
            FeatureSet::blink_mvp(),
        ));
    }

    #[test]
    #[should_panic]
    fn a_feature_set_without_gpio_and_time_has_no_descriptor() {
        let _ = esp32_device_descriptor_for_features(&ESP32_DEVKIT_V1, 0, FeatureSet::EMPTY);
    }
}
