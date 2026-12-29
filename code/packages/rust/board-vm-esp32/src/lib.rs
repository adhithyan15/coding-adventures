#![no_std]

use board_vm_device::{
    BoardVmDevice, DeviceDescriptor, BLINK_MVP_CAPABILITIES, DEFAULT_MAX_FRAME_PAYLOAD,
};
use board_vm_ir::CapabilitySet;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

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
    pub capabilities: CapabilitySet,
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
    pub supports_touch: bool,
    pub boot_strap: bool,
    pub notes: &'static str,
}

impl DigitalPinDescriptor {
    pub const fn supports_mode(self, mode: GpioMode) -> bool {
        match mode {
            GpioMode::Input => self.supports_input,
            GpioMode::Output => self.supports_output,
            GpioMode::InputPullup => self.supports_input && self.supports_pullup,
            GpioMode::InputPulldown => self.supports_input && self.supports_pulldown,
        }
    }
}

pub const ESP32_DEVKIT_V1_DIGITAL_PINS: [DigitalPinDescriptor; 30] = [
    pin(
        0,
        "GPIO0/BOOT",
        true,
        true,
        true,
        true,
        false,
        true,
        true,
        "boot strap; avoid changing during reset",
    ),
    // No mode: UART0 carries the live image's link (BVM22, "Transport
    // pins have no mode"). A program that drove it would cut the host off.
    pin(
        1,
        "GPIO1/TX0",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "UART0 transmit; the Board VM host link and flashing console; reserved",
    ),
    pin(
        2,
        "GPIO2/LED",
        true,
        true,
        true,
        true,
        false,
        true,
        true,
        "common onboard LED; boot strap on many modules",
    ),
    // No mode: UART0 carries the live image's link (BVM22, "Transport
    // pins have no mode"). A program that drove it would cut the host off.
    pin(
        3,
        "GPIO3/RX0",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "UART0 receive; the Board VM host link and flashing console; reserved",
    ),
    pin(
        4,
        "GPIO4",
        true,
        true,
        true,
        true,
        false,
        true,
        false,
        "GPIO / touch-capable",
    ),
    pin(
        5,
        "GPIO5",
        true,
        true,
        true,
        true,
        false,
        false,
        true,
        "GPIO / common SPI CS; boot strap",
    ),
    pin(
        12,
        "GPIO12",
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        "ADC2 / touch; boot strap",
    ),
    pin(
        13,
        "GPIO13",
        true,
        true,
        true,
        true,
        true,
        true,
        false,
        "ADC2 / touch",
    ),
    pin(
        14,
        "GPIO14",
        true,
        true,
        true,
        true,
        true,
        true,
        false,
        "ADC2 / touch",
    ),
    pin(
        15,
        "GPIO15",
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        "ADC2 / touch; boot strap",
    ),
    pin(
        16, "GPIO16", true, true, true, true, false, false, false, "GPIO",
    ),
    pin(
        17, "GPIO17", true, true, true, true, false, false, false, "GPIO",
    ),
    pin(
        18,
        "GPIO18/SCK",
        true,
        true,
        true,
        true,
        false,
        false,
        false,
        "common SPI clock",
    ),
    pin(
        19,
        "GPIO19/MISO",
        true,
        true,
        true,
        true,
        false,
        false,
        false,
        "common SPI input",
    ),
    pin(
        21,
        "GPIO21/SDA",
        true,
        true,
        true,
        true,
        false,
        false,
        false,
        "common I2C SDA",
    ),
    pin(
        22,
        "GPIO22/SCL",
        true,
        true,
        true,
        true,
        false,
        false,
        false,
        "common I2C SCL",
    ),
    pin(
        23,
        "GPIO23/MOSI",
        true,
        true,
        true,
        true,
        false,
        false,
        false,
        "common SPI output",
    ),
    pin(
        25,
        "GPIO25/DAC1",
        true,
        true,
        true,
        true,
        true,
        false,
        false,
        "ADC2 / DAC1",
    ),
    pin(
        26,
        "GPIO26/DAC2",
        true,
        true,
        true,
        true,
        true,
        false,
        false,
        "ADC2 / DAC2",
    ),
    pin(
        27,
        "GPIO27",
        true,
        true,
        true,
        true,
        true,
        true,
        false,
        "ADC2 / touch",
    ),
    pin(
        32,
        "GPIO32",
        true,
        true,
        true,
        true,
        true,
        true,
        false,
        "ADC1 / touch",
    ),
    pin(
        33,
        "GPIO33",
        true,
        true,
        true,
        true,
        true,
        true,
        false,
        "ADC1 / touch",
    ),
    pin(
        34,
        "GPIO34/ADC1",
        true,
        false,
        false,
        false,
        true,
        false,
        false,
        "input-only; no internal pulls",
    ),
    pin(
        35,
        "GPIO35/ADC1",
        true,
        false,
        false,
        false,
        true,
        false,
        false,
        "input-only; no internal pulls",
    ),
    pin(
        36,
        "GPIO36/VP",
        true,
        false,
        false,
        false,
        true,
        false,
        false,
        "input-only; no internal pulls",
    ),
    pin(
        39,
        "GPIO39/VN",
        true,
        false,
        false,
        false,
        true,
        false,
        false,
        "input-only; no internal pulls",
    ),
    pin(
        6,
        "GPIO6/FLASH",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "reserved for module flash",
    ),
    pin(
        7,
        "GPIO7/FLASH",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "reserved for module flash",
    ),
    pin(
        8,
        "GPIO8/FLASH",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "reserved for module flash",
    ),
    pin(
        11,
        "GPIO11/FLASH",
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        "reserved for module flash",
    ),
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
    capabilities: CapabilitySet::blink_mvp(),
    digital_pins: &ESP32_DEVKIT_V1_DIGITAL_PINS,
};

pub trait Esp32Backend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError>;
    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError>;
    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError>;
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;
    /// What a program's `time.now_ms` reads: an error from a backend that
    /// knows its clock has failed (see `BoardHal::read_clock_ms`).
    fn read_clock_ms(&self) -> Result<u32, HalError>;

    /// Return `pin` to the safe state (BVM22, "The safe state"): undriven,
    /// which on the ESP32 is input with no pull, output disabled and the GPIO
    /// matrix detached from any peripheral. Called for a closed GPIO handle,
    /// for a `configure_gpio` that failed part way, and by the fault-stop
    /// hook. Releasing a pin that was never driven is harmless.
    ///
    /// There is deliberately no default: a backend that forgot it would
    /// leave every closed pin driven, which is the bug this replaces, so a
    /// backend without it does not compile.
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError>;
}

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
                assert!(
                    !pin.supports_input && !pin.supports_output,
                    "a transport pin has a mode"
                );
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
        let descriptor = esp32_device_descriptor(&ESP32_DEVKIT_V1, board_nonce);
        BoardVmDevice::new(descriptor, self)
    }
}

impl<B> BoardHal for Esp32Board<B>
where
    B: Esp32Backend,
{
    fn capabilities(&self) -> CapabilitySet {
        ESP32_DEVKIT_V1.capabilities
    }

    // Every method below that takes a pin, or a token that stands for one,
    // checks it against the pin table before the backend hears of it:
    //
    // | call         | refused with      | when                                  |
    // |--------------|-------------------|---------------------------------------|
    // | `gpio_open`  | `InvalidPin`      | no such pin in the table              |
    // |              | `UnsupportedMode` | the pin does not offer the mode (a    |
    // |              |                   | reserved flash pin offers none)       |
    // | `gpio_write` | `InvalidPin`      | the token is not a pin number (above  |
    // | `gpio_read`  |                   | `u16`, or not in the table)           |
    // |              | `UnsupportedMode` | the pin cannot drive / cannot read    |
    //
    // PWM, ADC, DAC and the buses are not implemented on this board: the
    // trait's defaults refuse them with `UnsupportedMode` without touching
    // anything.
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let pin = normalize_digital_pin(pin, mode)?;
        if let Err(error) = self.backend.configure_gpio(pin, mode) {
            // An open that fails returns no token, so the runtime can never
            // close it: the HAL must leave the pin as it found it (BVM22,
            // "a failing open leaves nothing attached"). If even that
            // release fails, the pin may be driven and nothing records it:
            // stop every pin and report a board fault (the run then faults
            // and releases the rest).
            if self.backend.release_gpio(pin).is_err() {
                self.fault_stop();
                return Err(HalError::BoardFault);
            }
            return Err(error);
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
        if !descriptor.supports_input && !descriptor.supports_output {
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

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        self.backend.read_clock_ms()
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // The runtime calls these from `release_all`. The trait gives them no
    // defaults, so every port states what each one does; a later step
    // generates the arms from the `features!` set.
    //
    // This board offers PWM, DAC, the LED matrix and the buses to nobody:
    // `capabilities()` leaves them out, and the trait's `pwm_write`,
    // `dac_write_u12`, `led_matrix_frame` and `*_open` refuse without
    // touching a register. So none of them can be driving or open, and each
    // release below has nothing to undo. (The runtime may still call
    // `pwm_release` for a pin whose `pwm_write` it recorded and the HAL
    // then refused: recording happens before the call.)
    const PIN_COUNT: u16 = ESP32_DEVKIT_V1_PIN_COUNT;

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

    /// Undrive every pin a program could drive: each pin in the table that
    /// has a mode. Reserved pins (the flash pins and the transport's, which
    /// have no mode) are never touched. A pin whose release fails is left,
    /// the rest are still released, and the answer is `false`.
    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for descriptor in ESP32_DEVKIT_V1_DIGITAL_PINS.iter() {
            let has_mode = descriptor.supports_input || descriptor.supports_output;
            if has_mode {
                all_released &= self.backend.release_gpio(descriptor.gpio).is_ok();
            }
        }
        all_released
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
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

pub const fn esp32_device_descriptor(
    target: &'static TargetDescriptor,
    board_nonce: u32,
) -> DeviceDescriptor<'static> {
    DeviceDescriptor {
        board_id: target.board_id,
        runtime_id: ESP32_VM_RUNTIME_ID,
        board_nonce,
        max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
        supports_store_program: false,
        capabilities: &BLINK_MVP_CAPABILITIES,
    }
}

pub fn devkit_v1_device<B>(backend: B, board_nonce: u32) -> Esp32Device<B>
where
    B: Esp32Backend,
{
    Esp32Board::devkit_v1(backend).into_device(board_nonce)
}

// This is a `const fn` that builds one `PinCapabilities` row; every argument is
// a distinct capability flag or label. Grouping them into a struct would just
// move the same fields around and lose the flat, table-like call sites below.
#[allow(clippy::too_many_arguments)]
const fn pin(
    gpio: u8,
    label: &'static str,
    supports_input: bool,
    supports_output: bool,
    supports_pullup: bool,
    supports_pulldown: bool,
    supports_adc: bool,
    supports_touch: bool,
    boot_strap: bool,
    notes: &'static str,
) -> DigitalPinDescriptor {
    DigitalPinDescriptor {
        gpio,
        label,
        supports_input,
        supports_output,
        supports_pullup,
        supports_pulldown,
        supports_adc,
        supports_touch,
        boot_strap,
        notes,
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
        clock_lost: bool,
    }

    impl FakeBackend {
        fn new() -> Self {
            Self {
                events: Vec::new(),
                now_ms: 0,
                clock_lost: false,
            }
        }
    }

    impl Esp32Backend for FakeBackend {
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

        fn read_clock_ms(&self) -> Result<u32, HalError> {
            if self.clock_lost {
                Err(HalError::BoardFault)
            } else {
                Ok(self.now_ms())
            }
        }

        fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
            self.events.push(Event::Release(pin));
            Ok(())
        }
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

    /// What the backend knows about its clock reaches the runtime: the board
    /// passes the fault on and does not answer with `now_ms` of its own.
    #[test]
    fn a_backend_that_lost_its_clock_is_heard_through_the_board() {
        let mut board = Esp32Board::devkit_v1(FakeBackend::new());
        assert_eq!(BoardHal::read_clock_ms(&board), Ok(0));
        board.backend_mut().clock_lost = true;
        assert_eq!(BoardHal::read_clock_ms(&board), Err(HalError::BoardFault));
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
}
