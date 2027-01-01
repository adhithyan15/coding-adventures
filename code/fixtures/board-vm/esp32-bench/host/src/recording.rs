//! # The reference VM trace
//!
//! A `BoardHal` that records every effect instead of touching hardware, with
//! the bench pin policy (GPIO2 and GPIO4 only; GPIO4 reads HIGH). Running a
//! workload on the real `board-vm-runtime` with this HAL gives the trace the
//! device runs and the oracle are compared against.

pub(crate) mod sensor;

use std::fmt::Write as _;

use board_vm_client::RunValue;
use board_vm_ir::{parse_module, FeatureSet};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, RunStatus, Runtime, Value};

/// Effect kinds, numbered as in core/bench_core.c.
pub const EV_OPEN: u8 = 1;
pub const EV_WRITE: u8 = 2;
pub const EV_READ: u8 = 3;
pub const EV_CLOSE: u8 = 4;
pub const EV_SLEEP: u8 = 5;

pub const VM_BUDGET: u32 = 10_000_000;

/// One effect as the trace records it: (kind, pin, argument).
pub type Event = (u8, u16, u16);

/// A reference run: its effects, its return (kind, value), and the number
/// of instructions it executed.
pub type Reference = (Vec<Event>, (u8, u32), u32);

#[derive(Default)]
pub struct RecordingHal {
    pub events: Vec<Event>,
}

impl BoardHal for RecordingHal {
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

    const FEATURES: FeatureSet = FeatureSet::blink_mvp();
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        if pin != 2 && pin != 4 {
            return Err(HalError::InvalidPin);
        }
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        self.events.push((EV_OPEN, pin, mode));
        Ok(pin as u32)
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.events
            .push((EV_WRITE, token as u16, (level == Level::High) as u16));
        Ok(())
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let level = if token == 4 { Level::High } else { Level::Low };
        self.events
            .push((EV_READ, token as u16, (level == Level::High) as u16));
        Ok(level)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.events.push((EV_CLOSE, token as u16, 0));
        Ok(())
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.events.push((EV_SLEEP, 0, duration_ms));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
}

/// (kind, value) as the firmware encodes a return: 0 unit, 1 bool, 2 u8,
/// 3 u16, 4 u32.
pub fn value_code(value: &Value) -> (u8, u32) {
    match *value {
        Value::Bool(b) => (1, b as u32),
        Value::U8(v) => (2, v as u32),
        Value::U16(v) => (3, v as u32),
        Value::U32(v) => (4, v),
        _ => (0, 0),
    }
}

pub fn run_value_code(values: &[RunValue]) -> (u8, u32) {
    match values.first() {
        Some(RunValue::Bool(b)) => (1, *b as u32),
        Some(RunValue::U8(v)) => (2, *v as u32),
        Some(RunValue::U16(v)) => (3, *v as u32),
        Some(RunValue::U32(v)) => (4, *v),
        _ => (0, 0),
    }
}

/// Run a module once on the real runtime; return (events, return code,
/// instructions executed).
pub fn run_reference(module: &[u8]) -> Result<Reference, String> {
    let parsed = parse_module(module).map_err(|e| format!("{e:?}"))?;
    if !parsed.const_pool.is_empty()
        && module == crate::workloads::sensor_loop().map_err(|e| format!("{e:?}"))?
    {
        return sensor::run(
            &parsed,
            Default::default(),
            board_vm_fake_peripherals::FaultPlan::new(),
        );
    }
    let mut runtime: Runtime<RecordingHal, 32, 16> = Runtime::new(RecordingHal::default());
    let report = runtime
        .run_code(parsed.code, VM_BUDGET)
        .map_err(|e| format!("{e:?}"))?;
    if report.status != RunStatus::Halted {
        return Err(format!("reference run ended {:?}", report.status));
    }
    let ret = value_code(&report.return_value);
    let events = core::mem::take(&mut runtime.hal_mut().events);
    Ok((events, ret, report.instructions_executed))
}

/// The `.vmtrace` text format read by check_host.py.
pub fn vm_trace(module: &[u8]) -> Result<String, String> {
    let (events, (kind, value), insns) = run_reference(module)?;
    let mut out = format!("return kind={kind} value={value} insns={insns}\n");
    for (k, pin, arg) in events {
        let _ = writeln!(out, "{k} {pin} {arg}");
    }
    Ok(out)
}
