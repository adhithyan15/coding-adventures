//! The generic scripted part, and a caller's own model.

mod support;

use board_vm_fake_peripherals::*;
use support::*;

const ADDRESS: u8 = 0x18;

fn registers<'p>() -> Part<'p> {
    // An MCP9808-shaped part: id registers and a temperature word.
    let map = RegisterMap::new()
        .with_reset(0x05, &[0xC1, 0x91])
        .with_reset(0x07, &[0x04, 0x00]);
    Part::Scripted(ScriptedPart::Registers(map))
}

#[test]
fn register_map_reads_writes_and_resets() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let plan = FaultPlan::new().with(FaultRule::once(Selector::Any, 3, FaultKind::PowerCycle));
    attach(&mut bus, ADDRESS, registers(), plan);
    assert_eq!(read(&mut bus, ADDRESS, 0x05), Ok([0xC1, 0x91]));
    bus.i2c_write(1, ADDRESS, &[0x01, 0xAA, 0xBB]).unwrap();
    assert_eq!(read(&mut bus, ADDRESS, 0x01), Ok([0xAA, 0xBB]));
    assert_eq!(read(&mut bus, ADDRESS, 0x01), Ok([0, 0]), "power cycled");
    let Some(Part::Scripted(ScriptedPart::Registers(map))) = bus.part_mut(1, ADDRESS) else {
        panic!("not a register map");
    };
    assert_eq!(map.get(0x07), 0x04);
    map.set(0x05, 0x99);
    assert_eq!(reg(&mut bus, ADDRESS, 0x05), 0x99);
    assert_eq!(RegisterMap::default().get(0), 0);
}

const STEPS: &[ScriptStep<'static>] = &[
    ScriptStep {
        write: &[0x07],
        reply: &[0x04, 0x00],
    },
    ScriptStep {
        write: &[0x01, 0x00],
        reply: &[],
    },
    ScriptStep {
        write: &[],
        reply: &[0x42],
    },
];

fn scripted<'c>(clock: &'c VirtualClock) -> FakeBus<'c> {
    let mut bus = FakeBus::new(clock, BusConfig::default());
    let part = Part::Scripted(ScriptedPart::Script(Script::new(STEPS)));
    attach(&mut bus, ADDRESS, part, FaultPlan::new());
    bus
}

fn outcome(bus: &mut FakeBus<'_>) -> (bool, Option<usize>) {
    let Some(Part::Scripted(ScriptedPart::Script(script))) = bus.part_mut(1, ADDRESS) else {
        panic!("not a script");
    };
    (script.finished(), script.failed_step())
}

#[test]
fn a_script_followed_exactly() {
    let clock = VirtualClock::new();
    let mut bus = scripted(&clock);
    assert_eq!(read(&mut bus, ADDRESS, 0x07), Ok([0x04, 0x00]));
    assert_eq!(outcome(&mut bus), (false, None));
    bus.i2c_write(1, ADDRESS, &[0x01, 0x00]).unwrap();
    let mut last = [0];
    bus.i2c_read(1, ADDRESS, &mut last).unwrap();
    assert_eq!(last, [0x42]);
    assert_eq!(outcome(&mut bus), (true, None));
    // Talking past the end is a failure too.
    bus.i2c_read(1, ADDRESS, &mut last).unwrap();
    assert_eq!(last, [0xFF]);
    assert_eq!(outcome(&mut bus), (false, Some(3)));
}

#[test]
fn a_script_catches_wrong_missing_and_extra_bytes() {
    let clock = VirtualClock::new();
    let mut bus = scripted(&clock);
    assert_eq!(
        bus.i2c_write(1, ADDRESS, &[0x06]),
        Err(BusError::DataNack { index: 0 })
    );
    assert_eq!(outcome(&mut bus), (false, Some(0)));

    let mut bus = scripted(&clock);
    read::<1>(&mut bus, ADDRESS, 0x07).unwrap(); // one byte short
    assert_eq!(outcome(&mut bus), (false, Some(0)));

    let mut bus = scripted(&clock);
    assert_eq!(read(&mut bus, ADDRESS, 0x07), Ok([0x04, 0x00, 0xFF]));
    assert_eq!(outcome(&mut bus), (false, Some(0)));
}

/// A caller's model: one register that counts reads.
struct Counter(u8, u32);

impl I2cTarget for Counter {
    fn start(&mut self, _now_us: u64) {}
    fn write_byte(&mut self, _now_us: u64, _byte: u8) -> bool {
        true
    }
    fn read_byte(&mut self, _now_us: u64) -> u8 {
        self.0 += 1;
        self.0
    }
    fn power_cycle(&mut self, _now_us: u64) {
        self.0 = 0;
        self.1 += 1;
    }
}

#[test]
fn a_custom_target() {
    let clock = VirtualClock::new();
    let mut counter = Counter(0, 0);
    {
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        let plan = FaultPlan::new().with(FaultRule::once(Selector::Any, 1, FaultKind::PowerCycle));
        assert!(bus.attach(0, 1, Part::Custom(&mut counter), plan).is_ok());
        let mut out = [0; 2];
        bus.i2c_read(0, 1, &mut out).unwrap();
        assert_eq!(out, [1, 2]);
        bus.i2c_read(0, 1, &mut out).unwrap();
        assert_eq!(out, [1, 2]);
    }
    assert_eq!(counter.1, 1);
}
