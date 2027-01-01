//! Isolated BMP388 oracle. No physical port is opened by the host.
use super::*;
use board_vm_fake_peripherals::{
    Bmp388, BusConfig, FakeBus, FaultPlan, Part, PeripheralBus, Timebase, VirtualClock,
};
use board_vm_runtime::{BusKind, BusLines};

struct Sensor<'a> {
    bus: FakeBus<'a>,
    clock: &'a VirtualClock,
    open: bool,
    events: Vec<Event>,
}

impl BoardHal for Sensor<'_> {
    const PIN_COUNT: u16 = 20;
    const FEATURES: FeatureSet = FeatureSet::blink_mvp().with(board_vm_ir::Feature::I2c);
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
        if kind == BusKind::I2c && bus == 0 {
            BusLines::new(&[18, 19])
        } else {
            BusLines::NONE
        }
    }
    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        if bus != 0 || self.open {
            return Err(HalError::ResourceBusy);
        }
        self.open = true;
        self.events.push((8, 0, 0));
        Ok(0)
    }
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        if token != 0 || !self.open {
            return Err(HalError::BoardFault);
        }
        self.open = false;
        self.events.push((11, 0, 0));
        Ok(())
    }
    fn i2c_write_u8(&mut self, t: u32, a: u16, v: u8) -> Result<(), HalError> {
        self.i2c_write(t, a, &[v])
    }
    fn i2c_write(&mut self, t: u32, a: u16, data: &[u8]) -> Result<(), HalError> {
        if !self.open || t != 0 || a != 0x76 {
            return Err(HalError::BoardFault);
        }
        let event = match data {
            [x] => (9, a, u16::from(*x)),
            [x, y] => (9, a | 128, u16::from_be_bytes([*x, *y])),
            _ => return Err(HalError::BoardFault),
        };
        self.bus
            .i2c_write(0, a as u8, data)
            .map_err(|_| HalError::BoardFault)?;
        self.events.push(event);
        Ok(())
    }
    fn i2c_read_u8(&mut self, t: u32, a: u16) -> Result<u8, HalError> {
        if !self.open || t != 0 || a != 0x76 {
            return Err(HalError::BoardFault);
        }
        let mut value = [0];
        self.bus
            .i2c_read(0, a as u8, &mut value)
            .map_err(|_| HalError::BoardFault)?;
        self.events.push((10, a, value[0].into()));
        Ok(value[0])
    }
    fn sleep_ms(&mut self, n: u16) -> Result<(), HalError> {
        self.clock.elapse_us(u64::from(n) * 1000);
        self.events.push((EV_SLEEP, 0, n));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        (self.clock.now_us() / 1000) as u32
    }
    fn gpio_open(&mut self, _: u16, _: GpioMode) -> Result<u32, HalError> {
        Err(HalError::InvalidPin)
    }
    fn gpio_write(&mut self, _: u32, _: Level) -> Result<(), HalError> {
        Err(HalError::InvalidPin)
    }
    fn gpio_read(&mut self, _: u32) -> Result<Level, HalError> {
        Err(HalError::InvalidPin)
    }
    fn gpio_close(&mut self, _: u32) -> Result<(), HalError> {
        Err(HalError::InvalidPin)
    }
    fn pwm_release(&mut self, _: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }
}

pub(super) fn run(
    module: &board_vm_ir::Module<'_>,
    part: Bmp388,
    plan: FaultPlan,
) -> Result<Reference, String> {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    bus.attach(0, 0x76, Part::Bmp388(part), plan)
        .map_err(|e| format!("{e:?}"))?;
    let mut vm: Runtime<_, 16, 8> = Runtime::new(Sensor {
        bus,
        clock: &clock,
        open: false,
        events: Vec::new(),
    });
    let report = vm
        .run_module(module, VM_BUDGET)
        .map_err(|e| format!("{e:?}"))?;
    let hal = vm.hal_mut();
    if report.status != RunStatus::Halted || hal.open || hal.events.last() != Some(&(11, 0, 0)) {
        return Err("sensor_loop did not release its bus".into());
    }
    Ok((
        core::mem::take(&mut hal.events),
        value_code(&report.return_value),
        report.instructions_executed,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_fake_peripherals::{FaultKind, FaultRule, Selector, BMP388_TRIM};

    #[test]
    fn exact_module_and_cleanup() {
        let bytes = crate::workloads::sensor_loop().unwrap();
        let m = parse_module(&bytes).unwrap();
        assert!(board_vm_ir::validate(&m, FeatureSet::blink_mvp(), 16).is_err());
        let (events, value, n) = run(&m, Bmp388::default(), FaultPlan::new()).unwrap();
        assert_eq!((value, n), ((4, 1650825547), 580));
        assert_eq!(events.len(), 64);
        assert_eq!(events[0], (8, 0, 0));
        assert_eq!(events[6], (5, 0, 10));
        assert_eq!(events.last(), Some(&(11, 0, 0)));
        let bytes: Vec<_> = events
            .iter()
            .filter(|e| e.0 == 10)
            .map(|e| e.2 as u8)
            .collect();
        assert_eq!(&bytes[8..], BMP388_TRIM);
    }
    #[test]
    fn refusal_releases_bus_and_nack_faults() {
        let bytes = crate::workloads::sensor_loop().unwrap();
        let module = parse_module(&bytes).unwrap();
        let fault = |kind| FaultPlan::new().with(FaultRule::forever(Selector::Any, 0, kind));
        for kind in [
            FaultKind::WrongChipId(0x60),
            FaultKind::NeverReady,
            FaultKind::BlankCalibration(0),
            FaultKind::BlankCalibration(255),
        ] {
            let (events, value, _) = run(&module, Bmp388::default(), fault(kind)).unwrap();
            assert_eq!(value, (4, 0));
            assert_eq!(events.last(), Some(&(11, 0, 0)));
        }
        assert!(run(&module, Bmp388::default(), fault(FaultKind::AddressNack)).is_err());
    }
}
