//! # Benchmark firmware: the Board VM half
//!
//! The board shell (an Arduino sketch, or the Pico's Rust firmware) and the
//! shared C bench core own the hardware and the serial port. This library
//! owns the Board VM. The two meet at the six `bvm_hook_*` functions declared
//! in `bvm_native.h`: [`BenchHal`] implements the VM's `BoardHal` by calling
//! exactly those hooks, and native-ejected code calls them too. So whether a
//! GPIO write comes from the interpreter or from compiled C, it goes through
//! the same function, which timestamps it with the same cycle counter.
//!
//! ```text
//!   live VM      host --USB--> protocol endpoint --> Runtime --+
//!   embedded VM  module bytes in flash ------------> Runtime --+--> bvm_hook_*()
//!   native       ejected C function ---------------------------+    (sketch)
//! ```
//!
//! Exactly one of the `live` / `embedded` features and one `board-*` feature
//! is enabled per build. The board feature selects the same VM limits and
//! protocol descriptor that board's production firmware uses.

#![no_std]

use core::panic::PanicInfo;

use board_vm_ir::FeatureSet;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Value};

#[cfg(feature = "sensor")]
use board_vm_ir::Feature;
#[cfg(feature = "sensor")]
use board_vm_runtime::{BusKind, BusLines};

#[cfg(all(feature = "live", feature = "embedded"))]
compile_error!("enable exactly one of `live` and `embedded`");

#[cfg(all(feature = "embedded-fast", feature = "board-uno-r4"))]
compile_error!("embedded-fast needs a board with qualified fast-form memory");

#[cfg(feature = "board-esp32")]
mod board {
    pub use board_vm_esp32::{
        ESP32_DEVKIT_V1_PIN_COUNT as PIN_COUNT, ESP32_VM_MAX_HANDLES as MAX_HANDLES,
        ESP32_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM, ESP32_VM_MAX_STACK_VALUES as MAX_STACK,
    };
    #[cfg(feature = "live")]
    /// Evaluated at build time; the per-boot nonce is set at init.
    pub const DESCRIPTOR: board_vm_device::DeviceDescriptor<'static> =
        board_vm_esp32::esp32_device_descriptor(&board_vm_esp32::ESP32_DEVKIT_V1, 0);

    /// The DevKit V1 pin table's answer for opening `pin` in `mode`.
    pub fn check_gpio_open(pin: u16, mode: GpioMode) -> Result<(), HalError> {
        match board_vm_esp32::digital_pin(pin) {
            None => Err(HalError::InvalidPin),
            Some(descriptor) if descriptor.supports_mode(mode) => Ok(()),
            Some(_) => Err(HalError::UnsupportedMode),
        }
    }
    use board_vm_runtime::{GpioMode, HalError};
}

#[cfg(feature = "board-uno-r4")]
mod board {
    pub use board_vm_uno_r4::{
        UNO_R4_PIN_COUNT as PIN_COUNT, UNO_R4_VM_MAX_HANDLES as MAX_HANDLES,
        UNO_R4_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM, UNO_R4_VM_MAX_STACK_VALUES as MAX_STACK,
    };
    #[cfg(feature = "live")]
    /// Evaluated at build time; the per-boot nonce is set at init. It offers
    /// what `BenchHal` implements (GPIO, sleep, clock), not the board's whole
    /// table: a board must advertise only what it can run, and the whole
    /// table's CAPS_REPORT does not fit a 256-byte frame. The ESP32 and Pico
    /// descriptors already list only these.
    pub const DESCRIPTOR: board_vm_device::DeviceDescriptor<'static> =
        board_vm_uno_r4::uno_r4_device_descriptor_for_capabilities(
            &board_vm_uno_r4::UNO_R4_WIFI,
            0,
            board_vm_ir::FeatureSet::blink_mvp(),
        );

    /// The Uno R4 pin table's answer for opening `pin` in `mode`.
    pub fn check_gpio_open(pin: u16, mode: GpioMode) -> Result<(), HalError> {
        match u8::try_from(pin)
            .ok()
            .and_then(board_vm_uno_r4::digital_pin)
        {
            None => Err(HalError::InvalidPin),
            Some(descriptor) if descriptor.supports_mode(mode) => Ok(()),
            Some(_) => Err(HalError::UnsupportedMode),
        }
    }
    use board_vm_runtime::{GpioMode, HalError};
}

#[cfg(feature = "board-pico")]
mod board {
    pub use board_vm_pico::{
        PICO_PIN_COUNT as PIN_COUNT, PICO_VM_MAX_HANDLES as MAX_HANDLES,
        PICO_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM, PICO_VM_MAX_STACK_VALUES as MAX_STACK,
    };
    #[cfg(feature = "live")]
    /// Evaluated at build time; the per-boot nonce is set at init.
    pub const DESCRIPTOR: board_vm_device::DeviceDescriptor<'static> =
        board_vm_pico::pico_device_descriptor(&board_vm_pico::PICO, 0);

    // Preserve the first matching descriptor and all four mode flags. The
    // compact table carries no board names or other cold descriptor data.
    #[cfg(any(feature = "embedded-fast", feature = "live-fast"))]
    const fn mode_bit(mode: GpioMode) -> u8 {
        match mode {
            GpioMode::Input => 1,
            GpioMode::Output => 2,
            GpioMode::InputPullup => 4,
            GpioMode::InputPulldown => 8,
        }
    }

    #[cfg(any(feature = "embedded-fast", feature = "live-fast"))]
    const fn pin_rights() -> [u8; PIN_COUNT as usize] {
        let mut rights = [0; PIN_COUNT as usize];
        let modes = [
            GpioMode::Input,
            GpioMode::Output,
            GpioMode::InputPullup,
            GpioMode::InputPulldown,
        ];
        let mut row = 0;
        while row < board_vm_pico::PICO_DIGITAL_PINS.len() {
            let desc = &board_vm_pico::PICO_DIGITAL_PINS[row];
            let pin = desc.gpio as usize;
            if rights[pin] == 0 {
                rights[pin] = 16;
                let mut index = 0;
                while index < modes.len() {
                    if desc.supports_mode(modes[index]) {
                        rights[pin] |= mode_bit(modes[index]);
                    }
                    index += 1;
                }
            }
            row += 1;
        }
        rights
    }

    #[cfg(any(feature = "embedded-fast", feature = "live-fast"))]
    #[cfg_attr(target_arch = "arm", link_section = ".data.board_vm_pin_rights")]
    static RIGHTS: [u8; PIN_COUNT as usize] = pin_rights();

    #[cfg(any(feature = "embedded-fast", feature = "live-fast"))]
    #[inline(always)]
    pub fn check_gpio_open(pin: u16, mode: GpioMode) -> Result<(), HalError> {
        match RIGHTS.get(usize::from(pin)).copied() {
            None | Some(0) => Err(HalError::InvalidPin),
            Some(bits) if bits & mode_bit(mode) != 0 => Ok(()),
            Some(_) => Err(HalError::UnsupportedMode),
        }
    }

    /// The Pico pin table's answer for opening `pin` in `mode`.
    #[cfg(not(any(feature = "embedded-fast", feature = "live-fast")))]
    pub fn check_gpio_open(pin: u16, mode: GpioMode) -> Result<(), HalError> {
        match board_vm_pico::digital_pin(pin) {
            None => Err(HalError::InvalidPin),
            Some(descriptor) if descriptor.supports_mode(mode) => Ok(()),
            Some(_) => Err(HalError::UnsupportedMode),
        }
    }
    use board_vm_runtime::{GpioMode, HalError};
}

#[cfg(not(any(
    feature = "board-esp32",
    feature = "board-uno-r4",
    feature = "board-pico"
)))]
compile_error!("enable one board-* feature");

#[allow(unused_imports)]
use board::MAX_PROGRAM;
use board::{MAX_HANDLES, MAX_STACK};

extern "C" {
    fn bvm_hook_gpio_open(pin: u16, mode: u8) -> i32;
    fn bvm_hook_gpio_write(pin: u16, level: u8) -> i32;
    fn bvm_hook_gpio_read(pin: u16) -> i32;
    fn bvm_hook_gpio_close(pin: u16) -> i32;
    fn bvm_hook_sleep_ms(duration_ms: u16) -> i32;
    fn bvm_hook_now_ms() -> u32;
    /// The board port's "stop and restart" (core/bench_port.h).
    fn port_panic() -> !;
}

/// The VM's view of the board: every operation is one hook call. The GPIO
/// token is the pin number, as in native code.
///
/// Two checks guard a pin, in order. `gpio_open` first asks the board's
/// descriptor crate (its compile-time pin table, BVM22 "The HAL checks every
/// pin and bus"), so a pin or mode the board forbids never reaches a hook.
/// Then the hooks enforce the bench's own policy (pins 2 and 4 only), which
/// is identical for every deployment mode, native code included.
///
/// `gpio_write`, `gpio_read` and `gpio_close` take a token, not a pin, and
/// are not re-checked against the table here: the runtime passes only a
/// token this HAL returned from a successful open, and the hooks re-check
/// the pin. Re-checking would add work to the measured toggle path, which
/// BVM20's numbers would then have to be re-measured for.
///
/// Release (BVM22): the runtime closes every handle a run leaves open when
/// the run ends (a fault, a foreground budget stop, a halt), through
/// `gpio_close`. The bench workloads close their own pins, so a well-behaved
/// run adds no close; one that faults adds the closes of what it held. The
/// bench core's close hook returns the pin to an undriven input on every
/// board port (bench_core.c), and the fault-stop hook closes both bench
/// pins.
struct BenchHal;

#[cfg(feature = "sensor")]
mod sensor {
    use super::HalError;

    #[cfg(feature = "board-esp32")]
    pub(super) const PINS: [u16; 2] = [21, 22];
    #[cfg(feature = "board-pico")]
    pub(super) const PINS: [u16; 2] = [0, 1];
    // The logical bus zero of the shared workload is the Qwiic connector.
    #[cfg(feature = "board-uno-r4")]
    pub(super) const PINS: [u16; 2] = [
        board_vm_uno_r4::UNO_R4_QWIIC_I2C_BUS.sda_pin as u16,
        board_vm_uno_r4::UNO_R4_QWIIC_I2C_BUS.scl_pin as u16,
    ];

    extern "C" {
        pub(super) fn bvm_sensor_open() -> i32;
        pub(super) fn bvm_sensor_write(address: u8, bytes: *const u8, len: u8) -> i32;
        pub(super) fn bvm_sensor_read_u8(address: u8) -> i32;
        pub(super) fn bvm_sensor_close() -> i32;
    }

    pub(super) fn status(code: i32) -> Result<(), HalError> {
        if code < 0 {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }

    pub(super) fn address(token: u32, address: u16) -> Result<u8, HalError> {
        if token == 0 && address == 0x76 {
            Ok(address as u8)
        } else {
            Err(HalError::InvalidPin)
        }
    }
}

/// The pins the bench policy lets a program use, released by the fault-stop
/// hook.
const BENCH_PINS: [u16; 2] = [2, 4];

fn hook_result(code: i32) -> Result<(), HalError> {
    if code < 0 {
        Err(HalError::InvalidPin)
    } else {
        Ok(())
    }
}

impl BoardHal for BenchHal {
    #[cfg(not(feature = "sensor"))]
    const FEATURES: FeatureSet = FeatureSet::blink_mvp();
    #[cfg(feature = "sensor")]
    const FEATURES: FeatureSet = FeatureSet::blink_mvp().with(Feature::I2c);

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        board::check_gpio_open(pin, mode)?;
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        if let Err(error) = hook_result(unsafe { bvm_hook_gpio_open(pin, mode) }) {
            // An open that fails leaves nothing attached (BVM22): the hook
            // refuses a pin before touching it, and the close is harmless.
            unsafe { bvm_hook_gpio_close(pin) };
            return Err(error);
        }
        Ok(pin as u32)
    }

    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        hook_result(unsafe { bvm_hook_gpio_write(token as u16, (level == Level::High) as u8) })
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        match unsafe { bvm_hook_gpio_read(token as u16) } {
            code if code < 0 => Err(HalError::InvalidPin),
            0 => Ok(Level::Low),
            _ => Ok(Level::High),
        }
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        hook_result(unsafe { bvm_hook_gpio_close(token as u16) })
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        hook_result(unsafe { bvm_hook_sleep_ms(duration_ms) })
    }

    fn now_ms(&self) -> u32 {
        unsafe { bvm_hook_now_ms() }
    }

    // ## Release (BVM22, "Run-time faults and release")
    //
    // The trait gives these no defaults (a later step generates them from
    // the `features!` set). This HAL offers GPIO and time only
    // (`FEATURES`); PWM, DAC, the matrix and the buses are refused by
    // the trait without a hook call, so none can be driving or open and
    // each release has nothing to undo.
    const PIN_COUNT: u16 = board::PIN_COUNT;

    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }

    #[cfg(not(feature = "sensor"))]
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    #[cfg(feature = "sensor")]
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
        if kind == BusKind::I2c && bus == 0 {
            BusLines::new(&sensor::PINS)
        } else {
            BusLines::NONE
        }
    }

    #[cfg(feature = "sensor")]
    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        if bus != 0 {
            return Err(HalError::InvalidPin);
        }
        sensor::status(unsafe { sensor::bvm_sensor_open() })?;
        Ok(0)
    }

    #[cfg(feature = "sensor")]
    fn i2c_write_u8(&mut self, token: u32, address: u16, byte: u8) -> Result<(), HalError> {
        self.i2c_write(token, address, &[byte])
    }

    #[cfg(feature = "sensor")]
    fn i2c_write(&mut self, token: u32, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        let address = sensor::address(token, address)?;
        if !(1..=2).contains(&bytes.len()) {
            return Err(HalError::UnsupportedMode);
        }
        sensor::status(unsafe {
            sensor::bvm_sensor_write(address, bytes.as_ptr(), bytes.len() as u8)
        })
    }

    #[cfg(feature = "sensor")]
    fn i2c_read_u8(&mut self, token: u32, address: u16) -> Result<u8, HalError> {
        let address = sensor::address(token, address)?;
        u8::try_from(unsafe { sensor::bvm_sensor_read_u8(address) })
            .map_err(|_| HalError::BoardFault)
    }

    #[cfg(feature = "sensor")]
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        if token != 0 {
            return Err(HalError::InvalidPin);
        }
        sensor::status(unsafe { sensor::bvm_sensor_close() })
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

    /// Close every pin the bench lets a program drive, each even after one
    /// fails, and answer whether every close succeeded.
    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for pin in BENCH_PINS {
            all_released &= hook_result(unsafe { bvm_hook_gpio_close(pin) }).is_ok();
        }
        #[cfg(feature = "sensor")]
        {
            all_released &= sensor::status(unsafe { sensor::bvm_sensor_close() }).is_ok();
        }
        all_released
    }

    /// No buses: nothing for a bus to hold.
    #[cfg(not(feature = "sensor"))]
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }
}

/// Result reported to the sketch, mirroring `bvm_native_result_t`.
#[repr(C)]
pub struct BenchResult {
    pub status: u8,
    pub kind: u8,
    pub value: u32,
    pub instructions: u32,
}

const STATUS_HALTED: u8 = 0;
const STATUS_FAULTED: u8 = 1;
const STATUS_BUDGET: u8 = 2;

fn encode_value(value: Value) -> (u8, u32) {
    match value {
        Value::Bool(b) => (1, b as u32),
        Value::U8(v) => (2, v as u32),
        Value::U16(v) => (3, v as u32),
        Value::U32(v) => (4, v),
        // Unit, and types no workload returns, report as unit.
        _ => (0, 0),
    }
}

#[cfg(feature = "embedded")]
mod embedded {
    use super::*;
    use board_vm_ir::{parse_module, validate, Module, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES};
    #[cfg(feature = "embedded-fast")]
    use board_vm_runtime::fast::{
        FastForm, FastRunError, Port, ProgramId, RanIn, Request, Workspace,
    };
    #[cfg(feature = "embedded-fast")]
    use board_vm_runtime::RuntimeError;
    use board_vm_runtime::{RunCursor, RunEnd, RunStatus, Runtime, RuntimeErrorKind};

    static MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded-module.bvm"));

    // The runtime is laid out by the build, like the live device: the Uno R4
    // WiFi's main stack is 1 KB, too small for boot-time temporaries.
    static mut RUNTIME: Runtime<BenchHal, MAX_STACK, MAX_HANDLES> = Runtime::new(BenchHal);
    static mut PARSED: Option<Module<'static>> = None;
    /// Set once a release has failed: the fault-stop hook has run, and the
    /// image halts, starting no further run (BVM22, "When release fails",
    /// the embedded row).
    static mut HALTED: bool = false;

    // The single immutable module has one program identity for the image's
    // lifetime. As on the size probe, its cache and replay workspace live in
    // statics so initializing them cannot consume the board's stack.
    #[cfg(feature = "embedded-fast")]
    const PROGRAM: ProgramId = ProgramId {
        slot: 0,
        generation: 1,
    };
    #[cfg(feature = "embedded-fast")]
    static mut CACHE: [u32; 2048] = [0; 2048];
    #[cfg(feature = "embedded-fast")]
    static mut FORM: FastForm<'static> = {
        let cache_ptr = &raw mut CACHE;
        // The fast form owns this static cache for the firmware's lifetime.
        FastForm::new(unsafe { &mut *cache_ptr })
    };
    #[cfg(feature = "embedded-fast")]
    static mut WORKSPACE: Workspace = Workspace::new();

    #[cfg(feature = "embedded-fast")]
    static mut TRANSLATION_CYCLES: u32 = 0;

    #[cfg(feature = "embedded-fast")]
    extern "C" {
        fn port_cycles() -> u32;
    }

    /// Boot report reads this after a successful immutable admission.
    #[cfg(feature = "embedded-fast")]
    #[no_mangle]
    pub unsafe extern "C" fn bench_embedded_translation_cycles() -> u32 {
        (&raw const TRANSLATION_CYCLES).read()
    }

    /// Parse and validate the compiled-in module once, at boot, the way a
    /// shipped embedded image would. Returns the module length, or -1.
    #[no_mangle]
    pub unsafe extern "C" fn bench_embedded_init() -> i32 {
        // black_box keeps the module as data the VM reads, not constants the
        // optimizer could fold into the interpreter.
        let bytes = core::hint::black_box(MODULE);
        let Ok(module) = parse_module(bytes) else {
            return -1;
        };
        // A module that requests persistent handles needs a handle an
        // earlier run left, and every trial starts released: it could never
        // start, so it is refused here, once.
        if module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0 {
            return -1;
        }
        // Validated once, here: a run uses `run_admitted_module_slice`.
        if validate(&module, BenchHal::FEATURES, MAX_STACK as u8).is_err() {
            return -1;
        }
        #[cfg(feature = "embedded-fast")]
        {
            let request = Request {
                slot: PROGRAM.slot,
                generation: PROGRAM.generation,
                module: &module,
                capabilities: BenchHal::FEATURES,
                port: Port::for_max_stack(MAX_STACK as u8, BenchHal::PIN_COUNT),
            };
            let form_ptr = &raw mut FORM;
            let workspace_ptr = &raw mut WORKSPACE;
            // A successful trial postpones release until its clock stops, so
            // only a checked image that supports keeping the stack can run.
            let start = port_cycles();
            let translation = (*form_ptr).translate_static(request, module, &mut *workspace_ptr);
            (&raw mut TRANSLATION_CYCLES).write(port_cycles().wrapping_sub(start));
            if !translation.is_ok_and(|info| info.keepable) {
                return -1;
            }
        }
        PARSED = Some(module);
        bytes.len() as i32
    }

    /// How a trial's run ends: a halt keeps what the program left, so that
    /// [`bench_embedded_release`] releases it after the clock stops. A
    /// fault or a budget stop still releases inside the run (BVM22's table;
    /// keep does not apply to them).
    const TRIAL_END: RunEnd = RunEnd {
        background: false,
        keep: true,
    };

    /// Run the module once from the start, through the module's own entry
    /// (its flags and constant pool, not just its code). Validation
    /// happened at init and the release comes after, so this measures
    /// interpretation only.
    #[no_mangle]
    #[cfg_attr(
        all(target_arch = "arm", feature = "board-pico", feature = "embedded-fast"),
        link_section = ".data.board_vm_invoke"
    )]
    #[cfg_attr(
        all(
            target_arch = "xtensa",
            feature = "board-esp32",
            feature = "embedded-fast"
        ),
        link_section = ".iram1.board_vm_invoke"
    )]
    #[inline(never)]
    pub unsafe extern "C" fn bench_embedded_run(budget: u32, out: *mut BenchResult) {
        // Raw pointers: references to a `static mut` are refused by the
        // compiler. The C core calls in from one thread only.
        let parsed_ptr = &raw const PARSED;
        let runtime_ptr = &raw mut RUNTIME;
        let halted_ptr = &raw mut HALTED;
        let Some(module) = *parsed_ptr else {
            (*out).status = STATUS_FAULTED;
            return;
        };
        if *halted_ptr {
            (*out).status = STATUS_FAULTED;
            return;
        }
        let runtime = &mut *runtime_ptr;
        #[cfg(not(feature = "embedded-fast"))]
        let trial =
            runtime.run_admitted_module_slice(&module, &mut RunCursor::new(), budget, TRIAL_END);
        #[cfg(feature = "embedded-fast")]
        let trial = {
            let form_ptr = &raw mut FORM;
            let workspace_ptr = &raw mut WORKSPACE;
            runtime
                .run_module_fast_slice(
                    &mut *form_ptr,
                    PROGRAM,
                    &module,
                    &mut *workspace_ptr,
                    &mut RunCursor::new(),
                    budget,
                    TRIAL_END,
                )
                .map_err(|error| match error {
                    FastRunError::Run(error) => error,
                    // Each embedded trial uses a fresh foreground cursor.
                    FastRunError::CursorInvalidated => RuntimeError {
                        ip: 0,
                        kind: RuntimeErrorKind::BoardFault,
                    },
                })
        };
        let result = match trial {
            Ok(report) => {
                let (kind, value) = encode_value(report.return_value);
                let status = match report.status {
                    RunStatus::Halted => STATUS_HALTED,
                    RunStatus::BudgetExceeded => STATUS_BUDGET,
                    RunStatus::Faulted => STATUS_FAULTED,
                };
                BenchResult {
                    status,
                    kind,
                    value,
                    instructions: report.instructions_executed,
                }
            }
            Err(error) => {
                // The runtime released whatever the faulted run held before
                // it returned. If that release failed there is no host to
                // retry it: stop the board and run nothing more.
                if matches!(
                    error.kind,
                    RuntimeErrorKind::CleanupFailed | RuntimeErrorKind::CleanupPending
                ) {
                    runtime.hal_mut().fault_stop();
                    *halted_ptr = true;
                }
                BenchResult {
                    status: STATUS_FAULTED,
                    kind: 0,
                    value: 0,
                    instructions: 0,
                }
            }
        };
        *out = result;
    }

    /// The C core asks after timing and release. A failed release stops
    /// further trials and makes even the last route unusable as evidence.
    #[cfg(feature = "embedded-fast")]
    #[no_mangle]
    pub unsafe extern "C" fn bench_embedded_ran_fast() -> u8 {
        let runtime_ptr = &raw const RUNTIME;
        (!(&raw const HALTED).read() && (*runtime_ptr).ran_in() == Some(RanIn::Fast)) as u8
    }

    /// Release what the last trial's halt kept (handles, the stack), after
    /// the C core has stopped the clock. If the release fails there is no
    /// host to retry it: stop the board and run nothing more.
    #[no_mangle]
    pub unsafe extern "C" fn bench_embedded_release() {
        let runtime_ptr = &raw mut RUNTIME;
        let halted_ptr = &raw mut HALTED;
        let runtime = &mut *runtime_ptr;
        if runtime.release_all().is_err() {
            runtime.hal_mut().fault_stop();
            *halted_ptr = true;
        }
    }
}

#[cfg(feature = "live")]
mod live {
    use super::*;
    use board_vm_device::{
        BoardVmDevice, DeviceByteStream, DeviceStreamEndpoint, DeviceStreamPoll,
    };
    #[cfg(feature = "live-fast")]
    use board_vm_runtime::fast::RanIn;

    // Provided by the shared C bench core: the serial stream with the bench's
    // text commands taken out, and the raw write path.
    extern "C" {
        fn bench_serial_read() -> i32;
        fn bench_serial_write(bytes: *const u8, len: usize) -> i32;
        #[cfg(feature = "live-fast")]
        fn port_cycles() -> u32;
    }

    #[cfg(feature = "live-fast")]
    static mut FAST_CACHE: [u32; 64] = [0; 64];

    #[cfg(feature = "live-fast")]
    fn read_cycles() -> u32 {
        unsafe { port_cycles() }
    }

    struct Wire;

    impl DeviceByteStream for Wire {
        type Error = ();

        fn read_byte(&mut self) -> Result<u8, ()> {
            self.try_read_byte()?.ok_or(())
        }

        fn try_read_byte(&mut self) -> Result<Option<u8>, ()> {
            Ok(u8::try_from(unsafe { bench_serial_read() }).ok())
        }

        fn write_all(&mut self, bytes: &[u8]) -> Result<(), ()> {
            if unsafe { bench_serial_write(bytes.as_ptr(), bytes.len()) } < 0 {
                Err(())
            } else {
                Ok(())
            }
        }
    }

    type Device = BoardVmDevice<'static, BenchHal, { board::MAX_PROGRAM }, MAX_STACK, MAX_HANDLES>;

    struct Live {
        device: Device,
        endpoint: Endpoint,
    }

    /// The endpoint's buffers: today's 1,024 / 512 / 256, or, for the W0
    /// static-RAM comparison only, the smallest sizes BVM27 2.6's assertions
    /// allow (wire 271, raw 265).
    #[cfg(not(feature = "small-endpoint"))]
    type Endpoint = DeviceStreamEndpoint<Wire>;
    #[cfg(feature = "small-endpoint")]
    type Endpoint = DeviceStreamEndpoint<Wire, 271, 265, 256>;

    // Laid out by the build, not built at boot. `Some(Live { device:
    // BoardVmDevice::new(..), .. })` made the whole device a stack temporary
    // (about 12 KB of frame on the ESP32), which overflowed the Arduino loop
    // task's 8 KB stack and crash-looped the board; the Uno R4 WiFi's main
    // stack is 1 KB. The constructors are `const fn` for this.
    static mut STATE: Live = Live {
        device: BoardVmDevice::new(board::DESCRIPTOR, BenchHal),
        endpoint: DeviceStreamEndpoint::new(Wire),
    };

    #[no_mangle]
    pub unsafe extern "C" fn bench_live_init(nonce: u32) {
        let state_ptr = &raw mut STATE;
        (*state_ptr).device.set_board_nonce(nonce);
        #[cfg(feature = "live-fast")]
        {
            // The C setup calls this once, before the endpoint is polled.
            let cache_ptr = &raw mut FAST_CACHE;
            (*state_ptr)
                .device
                .attach_fast_cache(&mut *cache_ptr, Some(read_cycles));
        }
    }

    #[cfg(feature = "live-fast")]
    #[no_mangle]
    pub unsafe extern "C" fn bench_live_fast_route() -> i32 {
        let state_ptr = &raw const STATE;
        match (*state_ptr).device.runtime().ran_in() {
            Some(RanIn::Fast) => 1,
            Some(RanIn::Stack(_)) => 0,
            None => -1,
        }
    }

    #[cfg(feature = "live-fast")]
    #[no_mangle]
    pub unsafe extern "C" fn bench_live_translation_cycles() -> u32 {
        let state_ptr = &raw const STATE;
        (*state_ptr).device.last_translation_cycles().unwrap_or(0)
    }

    /// Serve at most one complete frame. Returns 1 if a frame was served,
    /// 0 if no complete frame was waiting, -1 on a stream error.
    #[no_mangle]
    pub unsafe extern "C" fn bench_live_poll() -> i32 {
        // Through a raw pointer: a reference to a `static mut` is refused
        // by the compiler. The C core calls in from one thread only.
        let state_ptr = &raw mut STATE;
        let state = &mut *state_ptr;
        match state.endpoint.serve_available(&mut state.device) {
            Ok(DeviceStreamPoll::Served(_)) => 1,
            Ok(DeviceStreamPoll::Idle) => 0,
            Err(_) => -1,
        }
    }

    /// # W0 (BVM27): one slice turn, timed
    ///
    /// A *slice turn* is what the firmware loop does between two slices of a
    /// running program. Today's proxy for BVM27's turn (spec 2.5) is one look
    /// at the transport followed by one background slice of budget 1:
    ///
    /// ```text
    ///   t0 ── serve_available ── t1 ── poll_background(1) ── t2
    ///         (no byte waiting)        (run to the next check point)
    /// ```
    ///
    /// The host has started a background run first, so this drives the real
    /// device and endpoint with a real stored program. The C core clears its
    /// trace before each turn so the `now_ms` hook always takes the same path.
    #[cfg(feature = "w0")]
    mod w0 {
        use super::*;

        extern "C" {
            fn port_cycles() -> u32;
            fn bench_w0_clear_trace();
        }

        /// Totals over one trial of `turns` turns, in CPU cycles.
        #[repr(C)]
        pub struct W0Turns {
            pub serve_total: u32,
            pub poll_total: u32,
            pub turn_min: u32,
            pub turn_max: u32,
            /// Turns after which the run was still in flight.
            pub running: u32,
        }

        /// # Safety
        ///
        /// Called from the C core, outside `bench_live_poll`, with `out`
        /// pointing to a writable `W0Turns`.
        #[no_mangle]
        pub unsafe extern "C" fn bench_w0_turns(turns: u32, out: *mut W0Turns) {
            let state_ptr = &raw mut STATE;
            let state = &mut *state_ptr;
            let mut totals = W0Turns {
                serve_total: 0,
                poll_total: 0,
                turn_min: u32::MAX,
                turn_max: 0,
                running: 0,
            };
            for _ in 0..turns {
                bench_w0_clear_trace();
                let t0 = port_cycles();
                let served = state.endpoint.serve_available(&mut state.device);
                let t1 = port_cycles();
                let polled = state.device.poll_background(1);
                let t2 = port_cycles();
                // A frame or a fault would make this a different measurement.
                if !matches!(served, Ok(DeviceStreamPoll::Idle)) || !matches!(polled, Ok(Some(_))) {
                    break;
                }
                let turn = t2.wrapping_sub(t0);
                totals.serve_total = totals.serve_total.wrapping_add(t1.wrapping_sub(t0));
                totals.poll_total = totals.poll_total.wrapping_add(t2.wrapping_sub(t1));
                totals.turn_min = totals.turn_min.min(turn);
                totals.turn_max = totals.turn_max.max(turn);
                totals.running += 1;
            }
            *out = totals;
        }
    }

    // Keep the shared result helpers referenced in this configuration.
    #[allow(dead_code)]
    fn _uses(_: BenchResult) -> (u8, u32) {
        let _ = (STATUS_HALTED, STATUS_FAULTED, STATUS_BUDGET);
        encode_value(Value::Unit)
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    unsafe { port_panic() }
}

/// BVM25 5.4's size measurement (`fast_size.py`); in no shipped image.
#[cfg(feature = "size-probe")]
mod size_probe;
