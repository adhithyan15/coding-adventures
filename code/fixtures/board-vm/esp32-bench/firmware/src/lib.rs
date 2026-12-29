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

use board_vm_ir::CapabilitySet;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Value};

#[cfg(all(feature = "live", feature = "embedded"))]
compile_error!("enable exactly one of `live` and `embedded`");

#[cfg(feature = "board-esp32")]
mod board {
    pub use board_vm_esp32::{
        ESP32_VM_MAX_HANDLES as MAX_HANDLES, ESP32_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM,
        ESP32_VM_MAX_STACK_VALUES as MAX_STACK,
    };
    #[cfg(feature = "live")]
    /// Evaluated at build time; the per-boot nonce is set at init.
    pub const DESCRIPTOR: board_vm_device::DeviceDescriptor<'static> =
        board_vm_esp32::esp32_device_descriptor(&board_vm_esp32::ESP32_DEVKIT_V1, 0);
}

#[cfg(feature = "board-uno-r4")]
mod board {
    pub use board_vm_uno_r4::{
        UNO_R4_VM_MAX_HANDLES as MAX_HANDLES, UNO_R4_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM,
        UNO_R4_VM_MAX_STACK_VALUES as MAX_STACK,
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
            board_vm_ir::CapabilitySet::blink_mvp(),
        );
}

#[cfg(feature = "board-pico")]
mod board {
    pub use board_vm_pico::{
        PICO_VM_MAX_HANDLES as MAX_HANDLES, PICO_VM_MAX_PROGRAM_BYTES as MAX_PROGRAM,
        PICO_VM_MAX_STACK_VALUES as MAX_STACK,
    };
    #[cfg(feature = "live")]
    /// Evaluated at build time; the per-boot nonce is set at init.
    pub const DESCRIPTOR: board_vm_device::DeviceDescriptor<'static> =
        board_vm_pico::pico_device_descriptor(&board_vm_pico::PICO, 0);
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
/// token is the pin number, as in native code. Pin policy (which pins the
/// bench lets a program touch) lives in the hooks, so it is identical for
/// every deployment mode.
struct BenchHal;

fn hook_result(code: i32) -> Result<(), HalError> {
    if code < 0 {
        Err(HalError::InvalidPin)
    } else {
        Ok(())
    }
}

impl BoardHal for BenchHal {
    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        hook_result(unsafe { bvm_hook_gpio_open(pin, mode) })?;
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
    use board_vm_ir::{parse_module, validate, Module};
    use board_vm_runtime::{RunStatus, Runtime};

    static MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded-module.bvm"));

    // The runtime is laid out by the build, like the live device: the Uno R4
    // WiFi's main stack is 1 KB, too small for boot-time temporaries.
    static mut RUNTIME: Runtime<BenchHal, MAX_STACK, MAX_HANDLES> = Runtime::new(BenchHal);
    static mut PARSED: Option<Module<'static>> = None;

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
        if validate(&module, CapabilitySet::blink_mvp(), MAX_STACK as u8).is_err() {
            return -1;
        }
        PARSED = Some(module);
        bytes.len() as i32
    }

    /// Run the module once from the start. Validation happened at init, so
    /// this measures interpretation only.
    #[no_mangle]
    pub unsafe extern "C" fn bench_embedded_run(budget: u32, out: *mut BenchResult) {
        // Raw pointers: references to a `static mut` are refused by the
        // compiler. The C core calls in from one thread only.
        let parsed_ptr = &raw const PARSED;
        let runtime_ptr = &raw mut RUNTIME;
        let Some(module) = *parsed_ptr else {
            (*out).status = STATUS_FAULTED;
            return;
        };
        let runtime = &mut *runtime_ptr;
        let result = match runtime.run_code(module.code, budget) {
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
            Err(_) => {
                // Release whatever the faulted run left open.
                let _ = runtime.reset_vm();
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
}

#[cfg(feature = "live")]
mod live {
    use super::*;
    use board_vm_device::{
        BoardVmDevice, DeviceByteStream, DeviceStreamEndpoint, DeviceStreamPoll,
    };

    // Provided by the shared C bench core: the serial stream with the bench's
    // text commands taken out, and the raw write path.
    extern "C" {
        fn bench_serial_read() -> i32;
        fn bench_serial_write(bytes: *const u8, len: usize) -> i32;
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
