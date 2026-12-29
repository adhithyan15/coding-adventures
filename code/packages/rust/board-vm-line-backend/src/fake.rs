//! # Recording lines
//!
//! One fake that implements every line trait. It writes down each call, can be
//! told to fail any of them (with or without the call taking effect first),
//! and models just enough of a board for a test to see the consequences:
//! which pins are driven, what is attached to what, and who is holding the I2C
//! bus low.
//!
//! What it assumes about real lines is listed with each field; BVM28 step E7
//! checks each assumption once on hardware.

extern crate std;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::vec::Vec;

use crate::{
    AdcLine, CallGuard, Clock, GpioLines, I2cFault, I2cLine, I2cPins, LineFault, LinkPoll, Pull,
    PwmLines, Watchdog,
};

/// One recorded call: its name and its first two arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call(pub &'static str, pub u32, pub u32);

/// How a chosen call fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Nothing happens; the call reports failure.
    Refused,
    /// The call takes effect and then reports failure.
    AfterEffect,
}

#[derive(Default)]
pub struct FakeLines {
    pub calls: Vec<Call>,
    /// Calls that fail, by name. They keep failing until removed.
    pub failing: BTreeMap<&'static str, Failure>,
    /// How many calls have been made to fail.
    pub faults_given: u32,

    /// Pins whose output is enabled.
    pub driven: BTreeSet<u8>,
    pub latch: BTreeMap<u8, bool>,
    pub pulls: BTreeMap<u8, Pull>,
    /// The level an outside circuit puts on an input pin.
    pub inputs: BTreeMap<u8, bool>,

    pub i2c_enabled: BTreeSet<u8>,
    /// The next transfers fail like this, until cleared.
    pub i2c_fault: Option<I2cFault>,
    /// What a read returns, repeated.
    pub i2c_reply: Vec<u8>,
    pub i2c_written: Vec<(u8, Vec<u8>)>,
    /// A target holds SDA low and lets go after this many clocks.
    pub sda_stuck_clocks: u8,
    /// SCL is held low from outside: no clock can be made.
    pub scl_stuck: bool,
    sda_low: bool,
    scl_low: bool,
    pub detached: bool,

    /// What the converter reads; `None` never finishes.
    pub adc_value: Option<u16>,
    /// Polls before the conversion is ready.
    pub adc_polls: u32,

    pub duties: BTreeMap<u8, u32>,
    /// Channel to pin.
    pub pwm: BTreeMap<u8, u8>,

    /// When the link was polled, in microseconds. Kept apart from `calls`, so
    /// that a test of an operation's order need not list the polls.
    pub polls: Vec<u64>,

    pub guard_armed: bool,
    pub feeds: u32,

    now: Cell<u64>,
    /// A clock that no longer advances.
    pub clock_stopped: bool,
    /// Time that passes each time the clock is read.
    pub read_costs_us: u64,
}

impl FakeLines {
    pub fn new() -> Self {
        Self {
            adc_value: Some(0),
            ..Self::default()
        }
    }

    /// Record `name`, and apply `effect` unless it is set to refuse.
    fn call(
        &mut self,
        name: &'static str,
        a: u32,
        b: u32,
        effect: impl FnOnce(&mut Self),
    ) -> Result<(), LineFault> {
        self.calls.push(Call(name, a, b));
        let failure = self.failing.get(name).copied();
        if failure != Some(Failure::Refused) {
            effect(self);
        }
        match failure {
            None => Ok(()),
            Some(_) => {
                self.faults_given += 1;
                Err(LineFault)
            }
        }
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.calls.iter().map(|call| call.0).collect()
    }

    pub fn advance_us(&self, microseconds: u64) {
        if !self.clock_stopped {
            self.now.set(self.now.get() + microseconds);
        }
    }

    fn transfer(&mut self, name: &'static str, bus: u8, address: u8) -> Result<(), I2cFault> {
        self.call(name, bus.into(), address.into(), |_| {})
            .map_err(|_| I2cFault::Other)?;
        assert!(self.guard_armed, "transfer without the guard");
        if let Some(fault) = self.i2c_fault {
            self.faults_given += 1;
            return Err(fault);
        }
        if self.scl_stuck || self.sda_stuck_clocks > 0 {
            return Err(I2cFault::Timeout);
        }
        if !self.i2c_enabled.contains(&bus) || self.detached {
            return Err(I2cFault::Other);
        }
        Ok(())
    }

    fn fill(&self, out: &mut [u8]) {
        for (slot, byte) in out.iter_mut().zip(self.i2c_reply.iter().cycle()) {
            *slot = *byte;
        }
    }
}

impl GpioLines for FakeLines {
    fn set_latch(&mut self, pin: u8, high: bool) -> Result<(), LineFault> {
        self.call("set_latch", pin.into(), high.into(), |lines| {
            lines.latch.insert(pin, high);
        })
    }

    fn enable_output(&mut self, pin: u8) -> Result<(), LineFault> {
        self.call("enable_output", pin.into(), 0, |lines| {
            lines.driven.insert(pin);
        })
    }

    fn configure_input(&mut self, pin: u8, pull: Pull) -> Result<(), LineFault> {
        self.call("configure_input", pin.into(), pull as u32, |lines| {
            lines.driven.remove(&pin);
            lines.pulls.insert(pin, pull);
        })
    }

    fn read_level(&mut self, pin: u8) -> Result<bool, LineFault> {
        self.call("read_level", pin.into(), 0, |_| {})?;
        if self.driven.contains(&pin) {
            return Ok(self.latch.get(&pin).copied().unwrap_or(false));
        }
        Ok(self
            .inputs
            .get(&pin)
            .copied()
            .unwrap_or(self.pulls.get(&pin) == Some(&Pull::Up)))
    }

    fn disconnect(&mut self, pin: u8) -> Result<(), LineFault> {
        self.call("disconnect", pin.into(), 0, |lines| {
            lines.driven.remove(&pin);
            lines.pulls.remove(&pin);
        })
    }
}

impl I2cLine for FakeLines {
    fn enable(&mut self, bus: u8, sda: u8, scl: u8) -> Result<(), LineFault> {
        self.call("enable", sda.into(), scl.into(), |lines| {
            lines.i2c_enabled.insert(bus);
        })
    }

    fn write(&mut self, bus: u8, address: u8, bytes: &[u8], _: u32) -> Result<(), I2cFault> {
        self.transfer("write", bus, address)?;
        self.i2c_written.push((address, bytes.to_vec()));
        Ok(())
    }

    fn read(&mut self, bus: u8, address: u8, out: &mut [u8], _: u32) -> Result<(), I2cFault> {
        self.transfer("i2c_read", bus, address)?;
        self.fill(out);
        Ok(())
    }

    fn write_read(
        &mut self,
        bus: u8,
        address: u8,
        bytes: &[u8],
        out: &mut [u8],
        _: u32,
    ) -> Result<(), I2cFault> {
        self.transfer("write_read", bus, address)?;
        self.i2c_written.push((address, bytes.to_vec()));
        self.fill(out);
        Ok(())
    }

    fn disable(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("disable", bus.into(), 0, |lines| {
            lines.i2c_enabled.remove(&bus);
        })
    }
}

impl I2cPins for FakeLines {
    fn detach(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("detach", bus.into(), 0, |lines| lines.detached = true)
    }

    fn drive_scl_low(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("drive_scl_low", bus.into(), 0, |lines| lines.scl_low = true)
    }

    fn release_scl(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("release_scl", bus.into(), 0, |lines| {
            // A rising edge clocks the stuck target on.
            if lines.scl_low && !lines.scl_stuck {
                lines.sda_stuck_clocks = lines.sda_stuck_clocks.saturating_sub(1);
            }
            lines.scl_low = false;
        })
    }

    fn drive_sda_low(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("drive_sda_low", bus.into(), 0, |lines| lines.sda_low = true)
    }

    fn release_sda(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("release_sda", bus.into(), 0, |lines| lines.sda_low = false)
    }

    fn read_sda(&mut self, bus: u8) -> Result<bool, LineFault> {
        self.call("read_sda", bus.into(), 0, |_| {})?;
        Ok(!self.sda_low && self.sda_stuck_clocks == 0)
    }

    fn read_scl(&mut self, bus: u8) -> Result<bool, LineFault> {
        self.call("read_scl", bus.into(), 0, |_| {})?;
        Ok(!self.scl_low && !self.scl_stuck)
    }

    fn attach(&mut self, bus: u8) -> Result<(), LineFault> {
        self.call("attach", bus.into(), 0, |lines| {
            lines.detached = false;
            lines.scl_low = false;
            lines.sda_low = false;
        })
    }
}

impl AdcLine for FakeLines {
    fn start(&mut self, pin: u8) -> Result<(), LineFault> {
        self.call("start", pin.into(), 0, |_| {})
    }

    fn poll(&mut self) -> Result<Option<u16>, LineFault> {
        self.call("poll", 0, 0, |_| {})?;
        if self.adc_polls > 0 {
            self.adc_polls -= 1;
            return Ok(None);
        }
        Ok(self.adc_value)
    }
}

impl PwmLines for FakeLines {
    fn set_duty(&mut self, channel: u8, counts: u32) -> Result<(), LineFault> {
        self.call("set_duty", channel.into(), counts, |lines| {
            lines.duties.insert(channel, counts);
        })
    }

    fn attach_channel(&mut self, channel: u8, pin: u8) -> Result<(), LineFault> {
        self.call("pwm_attach", channel.into(), pin.into(), |lines| {
            lines.pwm.insert(channel, pin);
            lines.driven.insert(pin);
        })
    }

    fn detach_channel(&mut self, channel: u8, pin: u8) -> Result<(), LineFault> {
        self.call("pwm_detach", channel.into(), pin.into(), |lines| {
            lines.pwm.remove(&channel);
            lines.driven.remove(&pin);
        })
    }
}

impl Clock for FakeLines {
    fn now_us(&self) -> u64 {
        self.advance_us(self.read_costs_us);
        self.now.get()
    }

    fn pause_us(&mut self, microseconds: u32) {
        self.advance_us(microseconds.into());
    }
}

impl CallGuard for FakeLines {
    fn arm(&mut self, milliseconds: u32) -> Result<(), LineFault> {
        self.call("arm", milliseconds, 0, |lines| lines.guard_armed = true)
    }

    fn disarm(&mut self) -> Result<(), LineFault> {
        self.call("disarm", 0, 0, |lines| lines.guard_armed = false)
    }
}

impl LinkPoll for FakeLines {
    fn poll_link(&mut self) {
        self.polls.push(self.now.get());
    }
}

impl Watchdog for FakeLines {
    fn feed(&mut self) -> Result<(), LineFault> {
        self.call("feed", 0, 0, |lines| lines.feeds += 1)
    }
}
