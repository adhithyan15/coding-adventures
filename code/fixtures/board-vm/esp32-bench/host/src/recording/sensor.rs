//! Isolated BMP388 oracle. No physical port is opened by the host.
use super::*;
use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};
use board_vm_device::{BoardVmDevice, DeviceDescriptor, BLINK_MVP_WITH_I2C_CAPABILITIES};
use board_vm_fake_peripherals::{
    Bmp388, BusConfig, FakeBus, FaultPlan, Part, PeripheralBus, Timebase, VirtualClock,
};
use board_vm_runtime::fast::RanIn;
use board_vm_runtime::{BusKind, BusLines};
use std::sync::OnceLock;
use std::time::Instant;

struct Sensor<'a> {
    bus: FakeBus<'a>,
    clock: &'a VirtualClock,
    open: bool,
    events: Vec<Event>,
}

struct SensorTransport<'a> {
    device: BoardVmDevice<'a, Sensor<'a>, 4096, 16, 8>,
    payload: [u8; 256],
}

impl RawFrameTransport for SensorTransport<'_> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.device
            .handle_raw_frame(request, &mut self.payload, out)
            .map_err(|_| TransportError::Io)
    }
}

fn host_counter_ns() -> u32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u32
}

pub(crate) fn live_sweep(edits: u8) -> Result<String, String> {
    if !(1..=30).contains(&edits) {
        return Err("BMP388 sweep expects 1 to 30 edits".into());
    }
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    bus.attach(0, 0x76, Part::Bmp388(Bmp388::default()), FaultPlan::new())
        .map_err(|e| format!("{e:?}"))?;
    let hal = Sensor {
        bus,
        clock: &clock,
        open: false,
        events: Vec::new(),
    };
    let descriptor = DeviceDescriptor {
        capabilities: &BLINK_MVP_WITH_I2C_CAPABILITIES,
        ..DeviceDescriptor::blink_mvp("virtual-bmp388", 1)
    };
    let mut cache = [0; 2048];
    let mut device = BoardVmDevice::new(descriptor, hal);
    device.attach_fast_cache(&mut cache, Some(host_counter_ns));
    let transport = SensorTransport {
        device,
        payload: [0; 256],
    };
    let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(transport);
    let _ = host_counter_ns();
    client.hello(42).map_err(|e| format!("{e:?}"))?;
    let mut csv =
        String::from("edit,module_bytes,translate_ns,upload_to_effects_ns,ran_in,trace_ok\n");
    for edit in 0..edits {
        let bytes = crate::workloads::sensor_edit(10 + edit).map_err(|e| format!("{e:?}"))?;
        let module = parse_module(&bytes).map_err(|e| format!("{e:?}"))?;
        let (expected, value, instructions) = run(&module, Bmp388::default(), FaultPlan::new())?;
        client
            .transport_mut()
            .device
            .runtime_mut()
            .hal_mut()
            .events
            .clear();
        let start = Instant::now();
        client
            .upload_program(1, &bytes)
            .map_err(|e| format!("{e:?}"))?;
        let reply = client
            .run(1, 0, VM_BUDGET, 0)
            .map_err(|e| format!("{e:?}"))?;
        let elapsed = start.elapsed().as_nanos();
        let dev = &mut client.transport_mut().device;
        let translation = dev
            .last_translation_cycles()
            .ok_or("expected translation attempt")?;
        let route = match dev.runtime().ran_in() {
            Some(RanIn::Fast) => "fast",
            Some(RanIn::Stack(_)) => "stack",
            None => return Err("no dispatch witness".into()),
        };
        if reply.status != board_vm_protocol::RunStatus::Halted
            || run_value_code(&reply.returns) != value
            || reply.instructions_executed != instructions
            || dev.runtime_mut().hal_mut().events != expected
        {
            return Err(format!("BMP388 edit {edit} disagrees with its oracle"));
        }
        writeln!(
            csv,
            "{edit},{},{translation},{elapsed},{route},true",
            bytes.len()
        )
        .unwrap();
    }
    Ok(csv)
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
