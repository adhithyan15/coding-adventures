//! An LED on an output pin. It only *watches*: the pin's history lives in the
//! bus, so the LED cannot disagree with what the board did.

use crate::bus::{FakeBus, PinChange, PinDrive, PinEvent};
use crate::clock::Timebase;

/// What a person would see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedState {
    On,
    Off,
    /// Lit at this many thousandths of full brightness.
    Dimmed(u16),
    /// Nothing drives the pin (or the LED is unplugged). It looks off, but the
    /// board is not *holding* it off.
    Undriven,
}

/// An LED wired to `pin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Led {
    pub pin: u16,
    /// True when driving the pin high lights it.
    pub active_high: bool,
}

impl Led {
    /// The state a drive produces.
    pub fn state_of(&self, drive: PinDrive) -> LedState {
        let permille = match drive {
            PinDrive::Undriven => return LedState::Undriven,
            PinDrive::Low => 0,
            PinDrive::High => 1000,
            PinDrive::Pwm(duty) => (u32::from(duty) * 1000 / u32::from(u16::MAX)) as u16,
        };
        let lit = if self.active_high {
            permille
        } else {
            1000 - permille
        };
        match lit {
            0 => LedState::Off,
            1000 => LedState::On,
            partly => LedState::Dimmed(partly),
        }
    }

    /// How it looks now.
    pub fn state(&self, bus: &mut FakeBus<'_>) -> LedState {
        let drive = bus.drive(self.pin);
        if bus.pin_present(self.pin) {
            self.state_of(drive)
        } else {
            LedState::Undriven
        }
    }

    /// Every change to its pin, releases included, as `(event, what it looked
    /// like after)`.
    pub fn history<'b, 'p, C: Timebase + 'b>(
        &'b self,
        bus: &'b mut FakeBus<'p, C>,
    ) -> impl Iterator<Item = (PinEvent, LedState)> + use<'b, 'p, C> {
        bus.pin_events()
            .filter(|event| event.pin == self.pin)
            .map(|event| {
                let state = match event.change {
                    PinChange::Drive(drive) => self.state_of(drive),
                    PinChange::Release(_) => LedState::Undriven,
                };
                (event, state)
            })
    }
}
