//! What a virtual board needs of the bus (BVM26 F2): it owns its clock, it
//! can cross threads, and a test can hold an input at a level.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use board_vm_fake_peripherals::*;

#[derive(Clone, Default)]
struct Shared(Arc<AtomicU64>);

impl Timebase for Shared {
    fn now_us(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    fn elapse_us(&self, delta_us: u64) {
        self.0.fetch_add(delta_us, Ordering::SeqCst);
    }
}

#[test]
fn a_bus_can_own_its_clock_and_cross_threads() {
    let clock = Shared::default();
    clock.elapse_us(100);
    let mut bus = FakeBus::with_clock(clock.clone(), BusConfig::default());
    assert_eq!(bus.boot_us(), 100);
    let part = Part::Bme280(Bme280::new(Environment::default()));
    assert!(bus.attach(0, 0x76, part, FaultPlan::new()).is_ok());
    let id = std::thread::spawn(move || {
        let mut id = [0];
        bus.i2c_write_read(0, 0x76, &[0xD0], &mut id).unwrap();
        bus.reset_board();
        (id[0], bus.boot_us())
    })
    .join()
    .unwrap();
    // The wire time moved the clock the test still holds.
    assert!(clock.now_us() > 100);
    assert_eq!(id, (0x60, clock.now_us()));
}

#[test]
fn a_set_level_is_read_until_the_board_drives_the_pin() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    for level in [Level::High, Level::Low] {
        bus.connect(4, Input::Level(level), FaultPlan::new())
            .unwrap();
        // It beats either pull.
        for pull in [Pull::Up, Pull::Down, Pull::None] {
            assert_eq!(bus.gpio_read(4, pull), Ok(level));
        }
    }
    bus.gpio_write(4, Level::High).unwrap();
    assert_eq!(bus.gpio_read(4, Pull::None), Ok(Level::High));
    bus.release(4, ReleaseReason::Close).unwrap();
    assert_eq!(bus.gpio_read(4, Pull::None), Ok(Level::Low));
}

#[test]
fn a_set_level_that_has_gone_away_leaves_the_pull() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let gone = FaultPlan::new().unplugged(0, None);
    bus.connect(4, Input::Level(Level::Low), gone).unwrap();
    assert_eq!(bus.gpio_read(4, Pull::Up), Ok(Level::High));
}
