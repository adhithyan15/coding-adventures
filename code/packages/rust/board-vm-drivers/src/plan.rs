//! The BVM18 resource plan and the sealed grants it hands out.
//!
//! A plan is the list of everything a program has taken: which I²C address on
//! which bus, which pin in which mode. It is like a sign-out sheet for tools:
//! two people cannot take the same tool, and you cannot take the drill's
//! battery to power something else.
//!
//! The plan is **board-agnostic**: the board's pins and bus routes arrive as a
//! [`BoardProfile`], built by the application from the host table for the
//! board it is talking to. A driver never sees it. The plan keeps its own
//! copy, so a session borrows nothing and a language binding can hold it.
//!
//! **Grants are a host convention, not an isolation boundary** (BVM26 section
//! 7): they stop accidents inside one program. Whoever can write to the
//! board's link has full control of the board.
//!
//! ```text
//!   bus 0 = SDA A4, SCL A5        claim i2c(0, 0x76)  takes A4 and A5
//!   analog(A4)                    refused: A4 is bus 0's line
//!   claim i2c(0, 0x6A)            fine: same bus, another address
//! ```

use crate::error::{DeviceError, ErrorKind};
use alloc::string::String;
use alloc::vec::Vec;
// Chips without atomic compare-and-swap (thumbv6m) have no `Arc`. Everywhere
// else it is `Arc`, which keeps a session `Send` for native extensions.
#[cfg(not(target_has_atomic = "ptr"))]
use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
use alloc::sync::Arc as Shared;
use board_vm_ir::features::{Feature, FeatureSet};

/// What one pin of a board can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinCaps<'a> {
    pub number: u8,
    /// A name from the board's table, such as `A0`; may be empty.
    pub label: &'a str,
    pub input: bool,
    pub output: bool,
    pub pullup: bool,
    pub pulldown: bool,
    pub adc: bool,
    pub pwm: bool,
    /// Kept by the board (its transport, say).
    pub reserved: bool,
}

/// The pins an I²C bus takes while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cRoute {
    pub bus: u8,
    pub sda: u8,
    pub scl: u8,
}

/// The board's table.
#[derive(Debug, Clone, Copy)]
pub struct BoardProfile<'a> {
    pub pins: &'a [PinCaps<'a>],
    pub i2c: &'a [I2cRoute],
    /// The bits of the board's PWM, `0` if its table does not say.
    pub pwm_bits: u8,
    /// The port is qualified to open an output without a glitch: it latches
    /// the level before it enables the driver (BVM26, "latch before
    /// direction"). `false` unless someone has checked.
    pub latch_before_direction: bool,
    /// The ADC's reference voltage in millivolts, if the table gives it.
    pub adc_reference_mv: Option<u16>,
}

/// A pin, by number or by the board's name for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRef<'a> {
    Number(u8),
    Label(&'a str),
}

/// The pull resistor of an input. There is no default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

/// How a pin was claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinMode {
    Output,
    Input(Pull),
    Analog,
    Pwm,
}

/// Which plan issued a grant, so that a grant from another plan is refused.
#[derive(Debug, Clone)]
struct Brand(Shared<u8>);

impl Brand {
    fn matches(&self, other: &Brand) -> bool {
        Shared::ptr_eq(&self.0, &other.0)
    }
}

/// The right to talk to **one address on one bus**. Sealed: its fields are
/// private, it cannot be copied, and only a [`ResourcePlan`] makes one.
#[derive(Debug)]
pub struct I2cDevice {
    bus: u8,
    address: u8,
    brand: Brand,
}

impl I2cDevice {
    pub fn bus(&self) -> u8 {
        self.bus
    }

    pub fn address(&self) -> u8 {
        self.address
    }
}

/// The right to use one pin in one mode. Sealed like [`I2cDevice`].
#[derive(Debug)]
pub struct PinGrant {
    pin: u8,
    mode: PinMode,
    brand: Brand,
}

impl PinGrant {
    pub fn pin(&self) -> u8 {
        self.pin
    }

    pub fn mode(&self) -> PinMode {
        self.mode
    }
}

fn config(detail: &'static str) -> DeviceError {
    DeviceError::because(ErrorKind::Config, detail)
}

/// What has been claimed on one board.
#[derive(Debug)]
pub struct ResourcePlan {
    /// The board's pins, each with its label copied out.
    table: Vec<(PinCaps<'static>, String)>,
    routes: Vec<I2cRoute>,
    pwm_bits: u8,
    latch_before_direction: bool,
    adc_reference_mv: Option<u16>,
    features: FeatureSet,
    brand: Brand,
    i2c: Vec<(u8, u8)>,
    pins: Vec<u8>,
}

impl ResourcePlan {
    /// A plan with nothing claimed. `features` is the board's own feature set.
    pub fn new(profile: BoardProfile<'_>, features: FeatureSet) -> Self {
        let table = profile
            .pins
            .iter()
            .map(|pin| (PinCaps { label: "", ..*pin }, String::from(pin.label)))
            .collect();
        Self {
            table,
            routes: profile.i2c.to_vec(),
            pwm_bits: profile.pwm_bits,
            latch_before_direction: profile.latch_before_direction,
            adc_reference_mv: profile.adc_reference_mv,
            features,
            brand: Brand(Shared::new(0)),
            i2c: Vec::new(),
            pins: Vec::new(),
        }
    }

    pub fn features(&self) -> FeatureSet {
        self.features
    }

    pub fn pwm_bits(&self) -> u8 {
        self.pwm_bits
    }

    pub fn adc_reference_mv(&self) -> Option<u16> {
        self.adc_reference_mv
    }

    pub fn latch_before_direction(&self) -> bool {
        self.latch_before_direction
    }

    fn require(&self, feature: Feature, detail: &'static str) -> Result<(), DeviceError> {
        if self.features.contains(feature) {
            Ok(())
        } else {
            Err(DeviceError::because(ErrorKind::UnsupportedBoard, detail))
        }
    }

    fn pin_caps(&self, pin: u8) -> Option<&PinCaps<'static>> {
        self.table
            .iter()
            .map(|(caps, _)| caps)
            .find(|caps| caps.number == pin)
    }

    /// The lines of the buses that already have a claim.
    fn bus_holds(&self, pin: u8) -> bool {
        self.routes.iter().any(|route| {
            (route.sda == pin || route.scl == pin)
                && self.i2c.iter().any(|(bus, _)| *bus == route.bus)
        })
    }

    /// Claim one I²C address.
    pub fn i2c_device(&mut self, bus: u8, address: u8) -> Result<I2cDevice, DeviceError> {
        self.require(Feature::I2c, "the board has no i2c")?;
        let route = *self
            .routes
            .iter()
            .find(|route| route.bus == bus)
            .ok_or_else(|| config("the board has no such I2C bus"))?;
        if !(0x08..=0x77).contains(&address) {
            return Err(config("an I2C address is 0x08 to 0x77"));
        }
        if self.i2c.contains(&(bus, address)) {
            return Err(config("that address is already claimed"));
        }
        for line in [route.sda, route.scl] {
            if self.pins.contains(&line) {
                return Err(config("a line of this bus is claimed as a pin"));
            }
            if self.pin_caps(line).is_some_and(|caps| caps.reserved) {
                return Err(config("a line of this bus is reserved"));
            }
            // Two buses routed to one pin cannot both be open.
            let shared = self.routes.iter().any(|other| {
                other.bus != bus
                    && (other.sda == line || other.scl == line)
                    && self.i2c.iter().any(|(held, _)| *held == other.bus)
            });
            if shared {
                return Err(config("a line of this bus belongs to another claimed bus"));
            }
        }
        self.i2c.push((bus, address));
        Ok(I2cDevice {
            bus,
            address,
            brand: self.brand.clone(),
        })
    }

    /// Claim one pin in one mode.
    pub fn pin(&mut self, which: PinRef<'_>, mode: PinMode) -> Result<PinGrant, DeviceError> {
        let feature = match mode {
            PinMode::Output | PinMode::Input(_) => Feature::Gpio,
            PinMode::Analog => Feature::Adc,
            PinMode::Pwm => Feature::Pwm,
        };
        self.require(feature, "the board lacks the feature this pin mode needs")?;
        let caps = *match which {
            PinRef::Number(number) => self.pin_caps(number),
            PinRef::Label(label) => self
                .table
                .iter()
                .find(|(_, name)| !label.is_empty() && name == label)
                .map(|(caps, _)| caps),
        }
        .ok_or_else(|| config("the board has no such pin"))?;
        let able = match mode {
            PinMode::Output => caps.output,
            PinMode::Input(Pull::None) => caps.input,
            PinMode::Input(Pull::Up) => caps.input && caps.pullup,
            PinMode::Input(Pull::Down) => caps.input && caps.pulldown,
            PinMode::Analog => caps.adc,
            PinMode::Pwm => caps.pwm,
        };
        if caps.reserved {
            return Err(config("the pin is reserved"));
        }
        if !able {
            return Err(config("the pin cannot do that"));
        }
        if self.pins.contains(&caps.number) || self.bus_holds(caps.number) {
            return Err(config("the pin is already claimed"));
        }
        self.pins.push(caps.number);
        Ok(PinGrant {
            pin: caps.number,
            mode,
            brand: self.brand.clone(),
        })
    }

    /// Whether this plan issued the grant. The executor refuses any other.
    pub fn issued(&self, device: &I2cDevice) -> bool {
        self.brand.matches(&device.brand)
    }

    /// The same, for a pin grant.
    pub fn issued_pin(&self, grant: &PinGrant) -> bool {
        self.brand.matches(&grant.brand)
    }
}
