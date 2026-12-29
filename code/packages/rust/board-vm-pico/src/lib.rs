#![no_std]

mod line_board;

pub use line_board::{PicoPolicy, PicoReleased, PicoRxRing, PICO_I2C_BUS, PICO_RX_BUFFER_BYTES};

use board_vm_device::{
    BoardVmDevice, DeviceDescriptor, BLINK_MVP_CAPABILITIES, DEFAULT_MAX_FRAME_PAYLOAD,
};
use board_vm_ir::FeatureSet;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

pub const PICO_CLOCK_HZ: u32 = 125_000_000;
pub const PICO_FLASH_BYTES: u32 = 2 * 1024 * 1024;
pub const PICO_SRAM_BYTES: u32 = 264 * 1024;
pub const PICO_OPERATING_VOLTAGE_MV: u16 = 3300;
pub const PICO_ONBOARD_LED_PIN: u8 = 25;
pub const PICO_W_WIRELESS_LED_GPIO: u8 = 0;
pub const PICO_VM_RUNTIME_ID: &str = "board-vm-pico";
pub const PICO_VM_MAX_PROGRAM_BYTES: usize = 8192;
pub const PICO_VM_MAX_STACK_VALUES: usize = 32;
pub const PICO_VM_MAX_HANDLES: usize = 16;

pub type PicoDevice<B> = BoardVmDevice<
    'static,
    PicoBoard<B>,
    PICO_VM_MAX_PROGRAM_BYTES,
    PICO_VM_MAX_STACK_VALUES,
    PICO_VM_MAX_HANDLES,
>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PicoVariant {
    Pico,
    PicoW,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardLed {
    Gpio(u8),
    WirelessChipGpio(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetDescriptor {
    pub board_id: &'static str,
    pub display_name: &'static str,
    pub variant: PicoVariant,
    pub mcu: &'static str,
    pub core: &'static str,
    pub isa: &'static str,
    pub rust_target: &'static str,
    pub clock_hz: u32,
    pub flash_bytes: u32,
    pub sram_bytes: u32,
    pub operating_voltage_mv: u16,
    pub onboard_led: Option<OnboardLed>,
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
    pub supports_pwm: bool,
    pub notes: &'static str,
}

impl DigitalPinDescriptor {
    /// Whether a program can open this pin at all.
    pub const fn has_mode(self) -> bool {
        self.supports_input || self.supports_output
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

pub const PICO_DIGITAL_PINS: [DigitalPinDescriptor; 29] = [
    pin(0, "GP0", false, "UART0 TX / I2C0 SDA capable"),
    pin(1, "GP1", false, "UART0 RX / I2C0 SCL capable"),
    pin(2, "GP2", false, "GPIO / I2C1 SDA capable"),
    pin(3, "GP3", false, "GPIO / I2C1 SCL capable"),
    pin(4, "GP4", false, "GPIO / I2C0 SDA capable"),
    pin(5, "GP5", false, "GPIO / I2C0 SCL capable"),
    pin(6, "GP6", false, "GPIO / I2C1 SDA capable"),
    pin(7, "GP7", false, "GPIO / I2C1 SCL capable"),
    pin(8, "GP8", false, "GPIO / I2C0 SDA capable"),
    pin(9, "GP9", false, "GPIO / I2C0 SCL capable"),
    pin(10, "GP10", false, "GPIO / SPI1 SCK capable"),
    pin(11, "GP11", false, "GPIO / SPI1 TX capable"),
    pin(12, "GP12", false, "GPIO / SPI1 RX capable"),
    pin(13, "GP13", false, "GPIO / SPI1 CS capable"),
    pin(14, "GP14", false, "GPIO"),
    pin(15, "GP15", false, "GPIO"),
    pin(16, "GP16", false, "GPIO / SPI0 RX capable"),
    pin(17, "GP17", false, "GPIO / SPI0 CS capable"),
    pin(18, "GP18", false, "GPIO / SPI0 SCK capable"),
    pin(19, "GP19", false, "GPIO / SPI0 TX capable"),
    pin(20, "GP20", false, "GPIO"),
    pin(21, "GP21", false, "GPIO"),
    pin(22, "GP22", false, "GPIO"),
    pin(
        23,
        "GP23",
        false,
        "board-internal power-save control on Pico",
    ),
    pin(24, "GP24", false, "board-internal VBUS sense on Pico"),
    pin(25, "GP25/LED", false, "standard Pico onboard LED"),
    pin(26, "GP26/ADC0", true, "ADC0 capable"),
    pin(27, "GP27/ADC1", true, "ADC1 capable"),
    pin(28, "GP28/ADC2", true, "ADC2 capable"),
];

/// The Pico W's table: the Pico's, with the lines to the wireless chip
/// (GP23 to GP25, [`PICO_W_WIRELESS_PINS`]) given no mode. They are
/// board-internal there: a program that drove GP23 would power the radio
/// off, and GP25 is its chip select, not an LED (BVM22, "Transport pins have
/// no mode"). No program can open them, and the fault-stop hook, which
/// undrives only pins with a mode, leaves them alone.
pub const PICO_W_DIGITAL_PINS: [DigitalPinDescriptor; 29] =
    wireless_lines_reserved(PICO_DIGITAL_PINS);

/// `pins` with the Pico W's wireless lines given no mode.
const fn wireless_lines_reserved(
    mut pins: [DigitalPinDescriptor; 29],
) -> [DigitalPinDescriptor; 29] {
    let mut index = 0;
    while index < pins.len() {
        let mut wireless = 0;
        while wireless < PICO_W_WIRELESS_PINS.len() {
            if pins[index].gpio == PICO_W_WIRELESS_PINS[wireless] {
                pins[index].supports_input = false;
                pins[index].supports_output = false;
                pins[index].supports_pullup = false;
                pins[index].supports_pulldown = false;
                pins[index].supports_adc = false;
                pins[index].supports_pwm = false;
                pins[index].notes = "Pico W line to the wireless chip; reserved";
            }
            wireless += 1;
        }
        index += 1;
    }
    pins
}

/// How many pin numbers the Pico's pin table spans: its highest GPIO number
/// plus one (GP28, so 29). BVM22 calls this `PIN_COUNT`. The Pico and the
/// Pico W share the table, so they share the count.
///
/// It is computed from the table at compile time, so the two cannot
/// disagree. The runtime sizes its record of driven pins by it and refuses a
/// `pwm.write` or `dac.write_u12` on a pin at or beyond it before the HAL is
/// asked.
pub const PICO_PIN_COUNT: u16 = pin_count(&PICO_DIGITAL_PINS);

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

pub const PICO: TargetDescriptor = TargetDescriptor {
    board_id: "raspberry-pi-pico",
    display_name: "Raspberry Pi Pico",
    variant: PicoVariant::Pico,
    mcu: "RP2040",
    core: "Dual-core Arm Cortex-M0+",
    isa: "Armv6-M Thumb",
    rust_target: "thumbv6m-none-eabi",
    clock_hz: PICO_CLOCK_HZ,
    flash_bytes: PICO_FLASH_BYTES,
    sram_bytes: PICO_SRAM_BYTES,
    operating_voltage_mv: PICO_OPERATING_VOLTAGE_MV,
    onboard_led: Some(OnboardLed::Gpio(PICO_ONBOARD_LED_PIN)),
    supports_wifi: false,
    supports_bluetooth: false,
    digital_pins: &PICO_DIGITAL_PINS,
};

pub const PICO_W: TargetDescriptor = TargetDescriptor {
    board_id: "raspberry-pi-pico-w",
    display_name: "Raspberry Pi Pico W",
    variant: PicoVariant::PicoW,
    mcu: "RP2040",
    core: "Dual-core Arm Cortex-M0+",
    isa: "Armv6-M Thumb",
    rust_target: "thumbv6m-none-eabi",
    clock_hz: PICO_CLOCK_HZ,
    flash_bytes: PICO_FLASH_BYTES,
    sram_bytes: PICO_SRAM_BYTES,
    operating_voltage_mv: PICO_OPERATING_VOLTAGE_MV,
    onboard_led: Some(OnboardLed::WirelessChipGpio(PICO_W_WIRELESS_LED_GPIO)),
    supports_wifi: true,
    supports_bluetooth: true,
    digital_pins: &PICO_W_DIGITAL_PINS,
};

pub trait PicoBackend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError>;
    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError>;
    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError>;
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;

    /// Return `pin` to the safe state (BVM22, "The safe state"): undriven,
    /// which on the RP2040 is output disabled, no pull, and the pad's
    /// function select back to none (`NULL`), so no peripheral drives it.
    /// Called for a closed GPIO handle, for a `configure_gpio` that failed
    /// part way, and by the fault-stop hook. Releasing a pin that was never
    /// driven is harmless.
    ///
    /// There is deliberately no default: a backend that forgot it would
    /// leave every closed pin driven, so a backend without it does not
    /// compile.
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError>;
}

/// The Pico W's lines to its wireless chip: GP23 (power on), GP24 (data)
/// and GP25 (chip select). [`PICO_W_DIGITAL_PINS`] gives them no mode.
pub const PICO_W_WIRELESS_PINS: [u8; 3] = [23, 24, 25];

/// The Board VM HAL for a Pico or Pico W, over a backend that owns the
/// RP2040's registers.
///
/// It records which of the two boards it is, and nothing else about the
/// target. Every pin check reads [`PICO_DIGITAL_PINS`], this crate's
/// compile-time table, the same table the host's tables are built from
/// (BVM22, "The HAL checks every pin and bus"). There is no constructor that
/// takes a descriptor: a table passed in at run time could say anything.
pub struct PicoBoard<B>
where
    B: PicoBackend,
{
    variant: PicoVariant,
    backend: B,
}

impl<B> PicoBoard<B>
where
    B: PicoBackend,
{
    pub const fn pico(backend: B) -> Self {
        Self {
            variant: PicoVariant::Pico,
            backend,
        }
    }

    pub const fn pico_w(backend: B) -> Self {
        Self {
            variant: PicoVariant::PicoW,
            backend,
        }
    }

    pub fn target(&self) -> &'static TargetDescriptor {
        match self.variant {
            PicoVariant::Pico => &PICO,
            PicoVariant::PicoW => &PICO_W,
        }
    }

    /// This board's pin table: the Pico's, or the Pico W's.
    fn pins(&self) -> &'static [DigitalPinDescriptor] {
        self.target().digital_pins
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn into_device(self, board_nonce: u32) -> PicoDevice<B> {
        let descriptor = pico_device_descriptor(self.target(), board_nonce);
        BoardVmDevice::new(descriptor, self)
    }
}

impl<B> BoardHal for PicoBoard<B>
where
    B: PicoBackend,
{
    const FEATURES: FeatureSet = FeatureSet::blink_mvp();

    // Every method below that takes a pin, or a token that stands for one,
    // checks it against the pin table before the backend hears of it:
    //
    // | call         | refused with      | when                                  |
    // |--------------|-------------------|---------------------------------------|
    // | `gpio_open`  | `InvalidPin`      | no such pin in the table              |
    // |              | `UnsupportedMode` | the pin does not offer the mode       |
    // | `gpio_write` | `InvalidPin`      | the token is not a pin number (above  |
    // | `gpio_read`  |                   | `u16`, or not in the table)           |
    // |              | `UnsupportedMode` | the pin cannot drive / cannot read    |
    //
    // PWM, ADC, DAC and the buses are not implemented on this board: the
    // trait's defaults refuse them with `UnsupportedMode` without touching
    // anything.
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let pin = normalize_digital_pin(self.pins(), pin, mode)?;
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
        let descriptor = token_pin(self.pins(), token)?;
        if !descriptor.supports_output {
            return Err(HalError::UnsupportedMode);
        }
        self.backend.write_gpio(descriptor.gpio, level)
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let descriptor = token_pin(self.pins(), token)?;
        if !descriptor.supports_input {
            return Err(HalError::UnsupportedMode);
        }
        self.backend.read_gpio(descriptor.gpio)
    }

    /// Undrive the pin. It was once a no-op, which left a closed output
    /// driving its last level through `STOP` and `RESET_VM`. A pin with no
    /// mode (a Pico W wireless line) was never opened: closing it is `Ok`
    /// and touches nothing, since touching would disturb the radio.
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        let descriptor = token_pin(self.pins(), token)?;
        if !descriptor.has_mode() {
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

    // ## Release (BVM22, "Run-time faults and release")
    //
    // The runtime calls these from `release_all`. The trait gives them no
    // defaults, so every port states what each one does; a later step
    // generates the arms from the `features!` set.
    //
    // This port offers PWM, DAC, the LED matrix and the buses to nobody:
    // `FEATURES` leaves them out, and the trait's `pwm_write`,
    // `dac_write_u12`, `led_matrix_frame` and `*_open` refuse without
    // touching a register. So none of them can be driving or open, and each
    // release below has nothing to undo.
    const PIN_COUNT: u16 = PICO_PIN_COUNT;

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

    /// Undrive every pin a program could drive: each pin in the board's
    /// table with a mode (on a Pico W, the wireless lines have none). The
    /// transport is the RP2040's own USB, which has no GPIO. A pin whose
    /// release fails is left, the rest are released, and the answer is
    /// `false`.
    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for descriptor in self.pins().iter() {
            if descriptor.has_mode() {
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

/// The pin a GPIO token stands for. The token is the pin number
/// `gpio_open` returned; it is narrowed with a checked conversion (a token
/// above `u16::MAX` is no pin, not pin `token % 65536`) and looked up again.
fn token_pin(
    pins: &'static [DigitalPinDescriptor],
    token: u32,
) -> Result<&'static DigitalPinDescriptor, HalError> {
    let pin = u16::try_from(token).map_err(|_| HalError::InvalidPin)?;
    table_pin(pins, pin).ok_or(HalError::InvalidPin)
}

/// The pin numbered `pin` in `pins`.
fn table_pin(
    pins: &'static [DigitalPinDescriptor],
    pin: u16,
) -> Option<&'static DigitalPinDescriptor> {
    pins.iter().find(|descriptor| descriptor.gpio as u16 == pin)
}

/// The Pico pin numbered `pin`, from the compile-time table. (The Pico
/// W's is [`PICO_W_DIGITAL_PINS`].)
pub fn digital_pin(pin: u16) -> Option<&'static DigitalPinDescriptor> {
    table_pin(&PICO_DIGITAL_PINS, pin)
}

pub fn is_valid_digital_pin(pin: u16, mode: GpioMode) -> bool {
    digital_pin(pin)
        .map(|descriptor| descriptor.supports_mode(mode))
        .unwrap_or(false)
}

pub const fn pico_device_descriptor(
    target: &'static TargetDescriptor,
    board_nonce: u32,
) -> DeviceDescriptor<'static> {
    DeviceDescriptor {
        board_id: target.board_id,
        runtime_id: PICO_VM_RUNTIME_ID,
        board_nonce,
        max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
        supports_store_program: false,
        capabilities: &BLINK_MVP_CAPABILITIES,
    }
}

pub fn pico_device<B>(backend: B, board_nonce: u32) -> PicoDevice<B>
where
    B: PicoBackend,
{
    PicoBoard::pico(backend).into_device(board_nonce)
}

pub fn pico_w_device<B>(backend: B, board_nonce: u32) -> PicoDevice<B>
where
    B: PicoBackend,
{
    PicoBoard::pico_w(backend).into_device(board_nonce)
}

const fn pin(
    gpio: u8,
    label: &'static str,
    supports_adc: bool,
    notes: &'static str,
) -> DigitalPinDescriptor {
    DigitalPinDescriptor {
        gpio,
        label,
        supports_input: true,
        supports_output: true,
        supports_pullup: true,
        supports_pulldown: true,
        supports_adc,
        supports_pwm: true,
        notes,
    }
}

fn normalize_digital_pin(
    pins: &'static [DigitalPinDescriptor],
    pin: u16,
    mode: GpioMode,
) -> Result<u8, HalError> {
    let descriptor = table_pin(pins, pin).ok_or(HalError::InvalidPin)?;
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

    impl PicoBackend for FakeBackend {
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
            pico_device_descriptor(&PICO, 0).capabilities,
            <PicoBoard<FakeBackend> as BoardHal>::FEATURES,
        ));
    }

    #[test]
    fn descriptor_targets_rp2040() {
        assert_eq!(PICO.mcu, "RP2040");
        assert_eq!(PICO.core, "Dual-core Arm Cortex-M0+");
        assert_eq!(PICO.rust_target, "thumbv6m-none-eabi");
        assert_eq!(PICO.clock_hz, 125_000_000);
        assert_eq!(PICO.operating_voltage_mv, 3300);
    }

    #[test]
    fn distinguishes_pico_and_pico_w_led_routes() {
        assert_eq!(PICO.onboard_led, Some(OnboardLed::Gpio(25)));
        assert_eq!(PICO_W.onboard_led, Some(OnboardLed::WirelessChipGpio(0)));
        // `supports_wifi` is a const-foldable field, so clippy sees a constant;
        // the assertion is still a meaningful check that PICO_W enables Wi-Fi.
        #[allow(clippy::assertions_on_constants)]
        {
            assert!(PICO_W.supports_wifi);
        }
    }

    #[test]
    fn knows_gp25_standard_pico_led_pin() {
        let gp25 = digital_pin(25).unwrap();
        assert_eq!(gp25.label, "GP25/LED");
        assert!(gp25.supports_output);
    }

    #[test]
    fn rejects_non_pico_gpio() {
        assert_eq!(
            normalize_digital_pin(&PICO_DIGITAL_PINS, 29, GpioMode::Input),
            Err(HalError::InvalidPin)
        );
    }

    #[test]
    fn blink_runs_through_abstract_pico_backend() {
        let board = PicoBoard::pico(FakeBackend::new());
        let mut runtime: Runtime<_, 8, 4> = Runtime::new(board);
        let mut module = [0u8; BLINK_MODULE_LEN];
        let len = write_blink_module(
            BlinkProgram {
                pin: PICO_ONBOARD_LED_PIN,
                high_ms: 100,
                low_ms: 100,
                max_stack: 4,
            },
            &mut module,
        )
        .unwrap();
        let module = parse_module(&module[..len]).unwrap();
        let report = runtime.run_module(&module, 13).unwrap();

        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(
            runtime.hal().backend().events,
            vec![
                Event::Configure(25, GpioMode::Output),
                Event::Write(25, Level::High),
                Event::Sleep(100),
                Event::Write(25, Level::Low),
                Event::Sleep(100),
                // The foreground budget stop ends the run: pin undriven.
                Event::Release(25),
            ]
        );
    }

    #[test]
    fn maps_target_metadata_to_device_descriptor() {
        let descriptor = pico_device_descriptor(&PICO_W, 0xC0DE_2040);

        assert_eq!(descriptor.board_id, PICO_W.board_id);
        assert_eq!(descriptor.runtime_id, PICO_VM_RUNTIME_ID);
        assert_eq!(descriptor.board_nonce, 0xC0DE_2040);
        assert_eq!(descriptor.max_frame_payload, DEFAULT_MAX_FRAME_PAYLOAD);
        assert_eq!(descriptor.capabilities.len(), BLINK_MVP_CAPABILITIES.len());
    }
    // ## The `const fn`s, run again at run time
    //
    // The tables and the count are built at compile time, where no test sees
    // the code run. Each is built again here and compared.

    #[test]
    fn the_pin_count_is_one_past_the_highest_pin() {
        let table = core::hint::black_box(&PICO_DIGITAL_PINS);
        assert_eq!(pin_count(table), 29);
        assert_eq!(pin_count(table), PICO_PIN_COUNT);
        assert_eq!(pin_count(&[]), 0);
    }

    #[test]
    fn a_row_has_every_digital_use_and_adc_only_if_said() {
        for adc in [false, true] {
            let row = core::hint::black_box(pin(9, "label", adc, "notes"));
            assert_eq!((row.gpio, row.label, row.notes), (9, "label", "notes"));
            assert!(row.supports_input && row.supports_output && row.supports_pwm);
            assert!(row.supports_pullup && row.supports_pulldown);
            assert_eq!(row.supports_adc, adc);
        }
    }

    #[test]
    fn the_pico_w_table_is_the_picos_with_the_wireless_lines_reserved() {
        let table = wireless_lines_reserved(core::hint::black_box(PICO_DIGITAL_PINS));
        assert_eq!(table, PICO_W_DIGITAL_PINS);
    }
}
