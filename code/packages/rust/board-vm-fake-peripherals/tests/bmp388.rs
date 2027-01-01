use board_vm_fake_peripherals::*;
mod support;
use support::{attach, read, reg, write};

#[test]
fn forced_mode_and_stop_pointer() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let addr = 0x76;
    attach(
        &mut bus,
        addr,
        Part::Bmp388(Bmp388::default()),
        FaultPlan::new(),
    );
    bus.i2c_write(1, addr, &[0]).unwrap();
    let mut id = [0];
    bus.i2c_read(1, addr, &mut id).unwrap();
    assert_eq!(id, [0x50]);
    assert_eq!(read::<21>(&mut bus, addr, 0x31).unwrap(), BMP388_TRIM);
    assert_eq!(reg(&mut bus, addr, 3), 0x10);
    for (r, v) in [(0x1b, 0), (0x1c, 0), (0x1b, 0x13)] {
        write(&mut bus, addr, r, v);
    }
    assert_eq!(reg(&mut bus, addr, 0x1b), 0x13);
    assert_eq!(reg(&mut bus, addr, 3), 0x10);
    clock.elapse_us(10_000);
    assert_eq!(reg(&mut bus, addr, 3), 0x70);
    assert_eq!(reg(&mut bus, addr, 0x1b), 3);
    assert_eq!(
        read::<3>(&mut bus, addr, 4).unwrap(),
        8_200_000u32.to_le_bytes()[..3]
    );
    assert_eq!(reg(&mut bus, addr, 3), 0x50);
    assert_eq!(
        read::<3>(&mut bus, addr, 7).unwrap(),
        8_350_000u32.to_le_bytes()[..3]
    );
    assert_eq!(reg(&mut bus, addr, 3), 0x10);
    write(&mut bus, addr, 0x7e, 0xb6);
    assert_eq!(read::<6>(&mut bus, addr, 4).unwrap(), [0; 6]);
    assert_eq!(reg(&mut bus, addr, 0x1b), 0);
    assert!(bus.i2c_write(1, addr, &[0x1c, 3]).is_err());
}
#[test]
fn fault_overrides_are_observable_and_resettable() {
    let mut part = Bmp388::default();
    assert_eq!(part.chip_id(), Some(80));
    part.inject(Override {
        chip_id: Some(0),
        calibration_fill: Some(255),
        never_ready: true,
        ..Override::default()
    });
    part.start(0);
    part.write_byte(0, 0x1b);
    part.write_byte(0, 0x13);
    for (r, value) in [(0, 0), (0x31, 255), (3, 0x10)] {
        part.start(5000);
        part.write_byte(5000, r);
        assert_eq!(part.register_pointer(), Some(r));
        assert_eq!(part.read_byte(5000), value);
    }
    assert_eq!(
        part.take_effects(),
        Effects {
            chip_id: true,
            calibration_fill: true,
            never_ready: true,
            data: false
        }
    );
    assert_eq!(part.take_effects(), Effects::default());
    assert!(part.supports(FaultKind::PowerCycle));
    assert!(!part.supports(FaultKind::OutOfRange(Extreme::Low)));
}
