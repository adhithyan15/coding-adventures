//! Scenario text: what is wired to a virtual board, and what goes wrong.
//!
//! A scenario is a string (this crate reads no file), one statement a line,
//! `#` starting a comment:
//!
//! ```text
//! board uno-r4-wifi
//! i2c 0 0x76 bme280   seed=7 temperature_centi_c=2900..3100
//! i2c 0 0x6a lsm6dsox seed=11 accel_z_mg=1000
//! i2c 0 0x18 script   reg.0x07=0400 reg.0x05=c191
//! adc A0 ramp 0..65535 step=256
//! fault i2c 0 0x76 nack register=0xF7 at=5 count=1
//! ```
//!
//! The Uno R4 WiFi firmware has no GPIO input, so a button goes on an
//! unqualified profile ([`Profile`]):
//!
//! ```text
//! board esp32
//! gpio 4 button press_at_ms=100,900 bounce_us=500
//! ```
//!
//! | Statement | Keys (all optional unless shown) |
//! | --- | --- |
//! | `board <profile>` (first) | |
//! | `i2c <bus> <address> bme280` | `seed`, `temperature_centi_c`, `pressure_pa`, `humidity_milli_pct` |
//! | `i2c <bus> <address> lsm6dsox` | `seed`, `accel_{x,y,z}_mg`, `gyro_{x,y,z}_mdps`, `temperature_centi_c` |
//! | `i2c <bus> <address> script` | `reg.<register>=<hex bytes>`: reset values |
//! | `gpio <pin> button` | `press_at_ms=a,b,..`, `held_ms` (50), `bounce_us`, `seed`, `to=ground\|supply` |
//! | `adc <pin> constant <v>` | |
//! | `adc <pin> ramp <a>..<b>` | `step` (1) |
//! | `adc <pin> noise <a>..<b>` | `seed` |
//! | `fault i2c <bus> <address> <kind>` | below |
//! | `fault gpio\|adc <pin> <kind>` | below |
//! | `fault board reset at_ms=<t>` | |
//!
//! A physical value is one number, or `a..b`: uniform seeded noise within
//! that range. A `<pin>` is a number, or `A0` to `A5` on the Uno R4.
//!
//! | Fault kind | Keys |
//! | --- | --- |
//! | `nack`, `arbitration_lost`, `never_ready`, `power_cycle`, `board_reset` | |
//! | `data_nack` | `after` (0) |
//! | `stuck` | `pulses`: clock pulses that free it (never) |
//! | `stretch` | `us` (required) |
//! | `wrong_id` | `id` (required) |
//! | `out_of_range` | `value=low\|high\|none` (required) |
//! | `blank_calibration` | `value` (required) |
//! | `unplug` | `from_ms` (required), `until_ms` |
//! | `power_blink` | `at_ms` (required) |
//!
//! All but the last two also take `register` (i2c only), `at` (the first
//! matching transaction affected, from 0) and `count` (a number, or
//! `forever`; 1). Times are milliseconds from when the scenario is loaded.
//!
//! ## Refusal
//!
//! Anything not listed is refused: an unknown word or key, a key twice, a
//! value out of range, a fault the part cannot act out. The text, its lines
//! and every number are bounded, so loading it costs a bounded amount, and no
//! text makes the parser panic.

use std::fmt;

use board_vm_fake_peripherals::{
    AnalogShape, AnalogSource, Bme280, Button, Count, Environment, Extreme, FaultKind, FaultPlan,
    FaultRule, Input, Lsm6dsox, Motion, Part, RegisterMap, ScriptedPart, Selector, Signal,
    Timebase, MAX_PRESSES, MAX_RULES, PINS,
};

use crate::{Options, Profile, SharedClock, VirtualBoard};

/// The longest scenario text.
pub const MAX_SCENARIO_BYTES: usize = 16 * 1024;
/// The most lines.
pub const MAX_SCENARIO_LINES: usize = 256;
/// The longest line.
pub const MAX_LINE_BYTES: usize = 512;
/// The latest time a statement may name: one day.
pub const MAX_TIME_MS: u64 = 86_400_000;

/// Why a scenario was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioError {
    /// From 1; 0 for the text as a whole.
    pub line: usize,
    pub reason: String,
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "scenario line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for ScenarioError {}

/// A word of the text, safe to put in a message.
fn shown(word: &str) -> String {
    let start: String = word.chars().take(32).collect();
    format!("{start:?}")
}

fn unknown(what: &str, word: &str) -> String {
    format!("unknown {what} {}", shown(word))
}

/// A decimal or `0x` number no larger than `max`. No sign, space or `_`.
fn number(word: &str, max: u64) -> Result<u64, String> {
    let (digits, radix) = match word.strip_prefix("0x") {
        Some(hex) => (hex, 16),
        None => (word, 10),
    };
    let plain = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
    plain
        .then(|| u64::from_str_radix(digits, radix).ok())
        .flatten()
        .filter(|&value| value <= max)
        .ok_or_else(|| format!("{} is not a number from 0 to {max}", shown(word)))
}

fn byte(word: &str) -> Result<u8, String> {
    number(word, u8::MAX.into()).map(|value| value as u8)
}

fn signed(word: &str, min: i32, max: i32) -> Result<i32, String> {
    let (sign, digits) = match word.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, word),
    };
    number(digits, i32::MAX as u64)
        .ok()
        .map(|value| sign * value as i64)
        .filter(|value| (i64::from(min)..=i64::from(max)).contains(value))
        .map(|value| value as i32)
        .ok_or_else(|| format!("{} is not a number from {min} to {max}", shown(word)))
}

/// `v`, or `a..b` as noise within that range.
fn signal(word: &str, min: i32, max: i32) -> Result<Signal, String> {
    let Some((low, high)) = word.split_once("..") else {
        return Ok(Signal::constant(signed(word, min, max)?));
    };
    let (low, high) = (signed(low, min, max)?, signed(high, min, max)?);
    if low > high {
        return Err(format!("{} runs backwards", shown(word)));
    }
    let half = (high - low) / 2;
    Ok(Signal::constant(low + half).with_noise(half))
}

/// The `key=value` words of a statement. Each key is taken once; any left
/// over is unknown.
struct Keys<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Keys<'a> {
    fn new(words: &[&'a str]) -> Result<Self, String> {
        let mut keys: Vec<(&str, &str)> = Vec::new();
        for word in words {
            let (key, value) = word.split_once('=').ok_or_else(|| unknown("word", word))?;
            if keys.iter().any(|(had, _)| *had == key) {
                return Err(format!("{} is given twice", shown(key)));
            }
            keys.push((key, value));
        }
        Ok(Self(keys))
    }

    fn take(&mut self, key: &str) -> Option<&'a str> {
        let at = self.0.iter().position(|(had, _)| *had == key)?;
        Some(self.0.remove(at).1)
    }

    fn need(&mut self, key: &str) -> Result<&'a str, String> {
        self.take(key).ok_or_else(|| format!("{key}= is missing"))
    }

    fn number(&mut self, key: &str, default: u64, max: u64) -> Result<u64, String> {
        self.take(key).map_or(Ok(default), |word| number(word, max))
    }

    fn signal(&mut self, key: &str, into: &mut Signal, min: i32, max: i32) -> Result<(), String> {
        if let Some(word) = self.take(key) {
            *into = signal(word, min, max)?;
        }
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        match self.0.first() {
            None => Ok(()),
            Some((key, _)) => Err(unknown("key", key)),
        }
    }
}

struct I2cPart {
    bus: u8,
    address: u8,
    part: Part<'static>,
    plan: Plan,
    line: usize,
}

struct Pin {
    pin: u16,
    input: Option<Input<'static>>,
    plan: Plan,
    line: usize,
}

/// A fault plan being filled, with the limits `FaultPlan` would panic on.
#[derive(Default)]
struct Plan {
    faults: FaultPlan,
    rules: usize,
    unplug: bool,
    blink: bool,
}

struct Parsed {
    profile: Profile,
    parts: Vec<I2cPart>,
    pins: Vec<Pin>,
    reset_at_us: Option<u64>,
}

impl Parsed {
    /// Where `pin` is in the list, adding it if it is new.
    fn pin(&mut self, pin: u16, line: usize) -> &mut Pin {
        let at = self.pins.iter().position(|had| had.pin == pin);
        let at = at.unwrap_or_else(|| {
            self.pins.push(Pin {
                pin,
                input: None,
                plan: Plan::default(),
                line,
            });
            self.pins.len() - 1
        });
        &mut self.pins[at]
    }

    fn pin_number(&self, word: &str) -> Result<u16, String> {
        if let Some(analog) = word.strip_prefix('A') {
            if self.profile != Profile::UnoR4Wifi {
                return Err(format!("{} names pins by number here", shown(word)));
            }
            return number(analog, 5).map(|n| 14 + n as u16);
        }
        number(word, PINS as u64 - 1).map(|n| n as u16)
    }

    fn statement(&mut self, words: &[&str], start_us: u64, line: usize) -> Result<(), String> {
        match words {
            ["i2c", bus, address, kind, rest @ ..] => {
                let (bus, address) = (byte(bus)?, byte(address)?);
                let part = part(kind, rest)?;
                if self
                    .parts
                    .iter()
                    .any(|p| (p.bus, p.address) == (bus, address))
                {
                    return Err("that address already has a part".into());
                }
                self.parts.push(I2cPart {
                    bus,
                    address,
                    part,
                    plan: Plan::default(),
                    line,
                });
                Ok(())
            }
            ["gpio", pin, "button", rest @ ..] => {
                let pin = self.pin_number(pin)?;
                let input = Input::Button(button(rest, start_us)?);
                self.wire(pin, input, line)
            }
            ["adc", pin, shape, value, rest @ ..] => {
                let pin = self.pin_number(pin)?;
                let input = Input::Analog(analog(shape, value, rest)?);
                self.wire(pin, input, line)
            }
            ["fault", "board", "reset", rest @ ..] => {
                let mut keys = Keys::new(rest)?;
                let at = number(keys.need("at_ms")?, MAX_TIME_MS)?;
                keys.finish()?;
                if self.reset_at_us.is_some() {
                    return Err("one board reset may be scheduled".into());
                }
                self.reset_at_us = Some(start_us.saturating_add(at * 1000));
                Ok(())
            }
            ["fault", "i2c", bus, address, kind, rest @ ..] => {
                let (bus, address) = (byte(bus)?, byte(address)?);
                let part = self
                    .parts
                    .iter_mut()
                    .find(|p| (p.bus, p.address) == (bus, address))
                    .ok_or("no part is declared there")?;
                fault(&mut part.plan, kind, rest, true, start_us)
            }
            ["fault", "gpio" | "adc", pin, kind, rest @ ..] => {
                let pin = self.pin_number(pin)?;
                fault(&mut self.pin(pin, line).plan, kind, rest, false, start_us)
            }
            ["board", ..] => Err("board is named once".into()),
            _ => Err(unknown("statement", &words.join(" "))),
        }
    }

    fn wire(&mut self, pin: u16, input: Input<'static>, line: usize) -> Result<(), String> {
        let slot = self.pin(pin, line);
        if slot.input.is_some() {
            return Err("that pin is already wired".into());
        }
        slot.input = Some(input);
        slot.line = line;
        Ok(())
    }
}

fn part(kind: &str, words: &[&str]) -> Result<Part<'static>, String> {
    if kind == "script" {
        return script(words);
    }
    let mut keys = Keys::new(words)?;
    let seed = keys.number("seed", 0, u64::MAX)?;
    let part = match kind {
        "bme280" => {
            let mut world = Environment::default();
            keys.signal(
                "temperature_centi_c",
                &mut world.temperature_centi_c,
                -4000,
                8500,
            )?;
            keys.signal("pressure_pa", &mut world.pressure_pa, 30_000, 110_000)?;
            keys.signal(
                "humidity_milli_pct",
                &mut world.humidity_milli_pct,
                0,
                100_000,
            )?;
            Part::Bme280(Bme280::new(world).with_seed(seed))
        }
        "lsm6dsox" => {
            let mut motion = Motion::default();
            let [x, y, z] = &mut motion.accel_mg;
            for (key, axis) in [("accel_x_mg", x), ("accel_y_mg", y), ("accel_z_mg", z)] {
                keys.signal(key, axis, -16_000, 16_000)?;
            }
            let [x, y, z] = &mut motion.gyro_mdps;
            for (key, axis) in [("gyro_x_mdps", x), ("gyro_y_mdps", y), ("gyro_z_mdps", z)] {
                keys.signal(key, axis, -2_000_000, 2_000_000)?;
            }
            keys.signal(
                "temperature_centi_c",
                &mut motion.temperature_centi_c,
                -4000,
                8500,
            )?;
            Part::Lsm6dsox(Lsm6dsox::new(motion).with_seed(seed))
        }
        _ => return Err(unknown("part", kind)),
    };
    keys.finish()?;
    Ok(part)
}

/// `reg.0x07=0400`: register 7 holds 0x04 and register 8 holds 0x00.
fn script(words: &[&str]) -> Result<Part<'static>, String> {
    let mut map = RegisterMap::new();
    let mut taken = [false; 256];
    for (key, hex) in Keys::new(words)?.0 {
        let register = key
            .strip_prefix("reg.")
            .ok_or_else(|| unknown("key", key))?;
        let first = usize::from(byte(register)?);
        let digits = hex.as_bytes();
        if digits.is_empty() || digits.len() % 2 != 0 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(format!("{} is not whole hex bytes", shown(hex)));
        }
        let mut values = Vec::with_capacity(digits.len() / 2);
        for pair in digits.chunks(2) {
            let text = std::str::from_utf8(pair).map_err(|_| "not hex")?;
            values.push(u8::from_str_radix(text, 16).map_err(|_| "not hex")?);
        }
        let slots = taken
            .get_mut(first..first + values.len())
            .ok_or("the bytes run past register 0xFF")?;
        if slots.iter().any(|&had| had) {
            return Err("a register is given twice".into());
        }
        slots.fill(true);
        map = map.with_reset(first as u8, &values);
    }
    Ok(Part::Scripted(ScriptedPart::Registers(map)))
}

fn button(words: &[&str], start_us: u64) -> Result<Button, String> {
    let mut keys = Keys::new(words)?;
    let seed = keys.number("seed", 0, u64::MAX)?;
    let bounce = keys.number("bounce_us", 0, 1_000_000)?;
    let held = keys.number("held_ms", 50, MAX_TIME_MS)?;
    let mut button = match keys.take("to") {
        None | Some("ground") => Button::to_ground(seed),
        Some("supply") => Button::to_supply(seed),
        Some(other) => return Err(unknown("wiring", other)),
    }
    .with_bounce_us(bounce);
    if let Some(list) = keys.take("press_at_ms") {
        for (count, at) in list.split(',').enumerate() {
            if count >= MAX_PRESSES {
                return Err(format!("a button takes {MAX_PRESSES} presses"));
            }
            let at = number(at, MAX_TIME_MS)?;
            button = button.press(start_us.saturating_add(at * 1000), held * 1000);
        }
    }
    keys.finish()?;
    Ok(button)
}

fn analog(shape: &str, value: &str, words: &[&str]) -> Result<AnalogSource<'static>, String> {
    fn sample(word: &str) -> Result<u16, String> {
        number(word, u16::MAX.into()).map(|v| v as u16)
    }
    let range = |word: &str| {
        let (low, high) = word
            .split_once("..")
            .ok_or_else(|| format!("{} is not a range a..b", shown(word)))?;
        let (low, high) = (sample(low)?, sample(high)?);
        if low > high {
            return Err(format!("{} runs backwards", shown(word)));
        }
        Ok((low, high))
    };
    let mut keys = Keys::new(words)?;
    let mut seed = 0;
    let shape = match shape {
        "constant" => AnalogShape::Constant(sample(value)?),
        "ramp" => {
            let (from, to) = range(value)?;
            let step = keys.number("step", 1, u16::MAX.into())? as u16;
            if step == 0 {
                return Err("a ramp's step is at least 1".into());
            }
            AnalogShape::Ramp { from, to, step }
        }
        "noise" => {
            let (low, high) = range(value)?;
            seed = keys.number("seed", 0, u64::MAX)?;
            let spread = (high - low) / 2;
            AnalogShape::Noise {
                mean: low + spread,
                spread,
            }
        }
        other => return Err(unknown("shape", other)),
    };
    keys.finish()?;
    Ok(AnalogSource::new(shape, seed))
}

fn fault(
    plan: &mut Plan,
    kind: &str,
    words: &[&str],
    on_a_part: bool,
    start_us: u64,
) -> Result<(), String> {
    let mut keys = Keys::new(words)?;
    let time = |word| number(word, MAX_TIME_MS).map(|ms| start_us.saturating_add(ms * 1000));
    match kind {
        "unplug" => {
            let from = time(keys.need("from_ms")?)?;
            let until = keys.take("until_ms").map(time).transpose()?;
            keys.finish()?;
            if until.is_some_and(|until| until <= from) {
                return Err("until_ms is not after from_ms".into());
            }
            if std::mem::replace(&mut plan.unplug, true) {
                return Err("one unplug may be given".into());
            }
            plan.faults = std::mem::take(&mut plan.faults).unplugged(from, until);
            return Ok(());
        }
        "power_blink" => {
            let at = time(keys.need("at_ms")?)?;
            keys.finish()?;
            if std::mem::replace(&mut plan.blink, true) {
                return Err("one power blink may be given".into());
            }
            plan.faults = std::mem::take(&mut plan.faults).power_cycle_at(at);
            return Ok(());
        }
        _ => {}
    }
    let kind = match kind {
        "nack" => FaultKind::AddressNack,
        "data_nack" => FaultKind::DataNack {
            after: keys.number("after", 0, u8::MAX.into())? as u8,
        },
        "arbitration_lost" => FaultKind::ArbitrationLost,
        "stuck" => FaultKind::StuckBus {
            release_after_pulses: keys.take("pulses").map(byte).transpose()?,
        },
        "stretch" => FaultKind::ClockStretch {
            us_per_byte: number(keys.need("us")?, u32::MAX.into())? as u32,
        },
        "wrong_id" => FaultKind::WrongChipId(byte(keys.need("id")?)?),
        "out_of_range" => FaultKind::OutOfRange(match keys.need("value")? {
            "low" => Extreme::Low,
            "high" => Extreme::High,
            "none" => Extreme::NoMeasurement,
            other => return Err(unknown("value", other)),
        }),
        "blank_calibration" => FaultKind::BlankCalibration(byte(keys.need("value")?)?),
        "never_ready" => FaultKind::NeverReady,
        "power_cycle" => FaultKind::PowerCycle,
        "board_reset" => FaultKind::BoardReset,
        other => return Err(unknown("fault", other)),
    };
    let select = match keys.take("register") {
        None => Selector::Any,
        Some(_) if !on_a_part => return Err("a pin has no registers".into()),
        Some(word) => Selector::Register(byte(word)?),
    };
    let from = keys.number("at", 0, u32::MAX.into())? as u32;
    let count = match keys.take("count") {
        Some("forever") => Count::Forever,
        word => Count::Times(word.map_or(Ok(1), |w| number(w, u32::MAX.into()))? as u32),
    };
    keys.finish()?;
    if plan.rules >= MAX_RULES {
        return Err(format!("a part or pin takes {MAX_RULES} faults"));
    }
    plan.rules += 1;
    plan.faults = std::mem::take(&mut plan.faults).with(FaultRule {
        select,
        from,
        count,
        kind,
    });
    Ok(())
}

fn parse(text: &str, start_us: u64) -> Result<Parsed, ScenarioError> {
    let fail = |line, reason: String| ScenarioError { line, reason };
    if text.len() > MAX_SCENARIO_BYTES {
        return Err(fail(0, format!("over {MAX_SCENARIO_BYTES} bytes")));
    }
    let mut parsed: Option<Parsed> = None;
    for (index, text) in text.lines().enumerate() {
        let line = index + 1;
        if line > MAX_SCENARIO_LINES {
            return Err(fail(0, format!("over {MAX_SCENARIO_LINES} lines")));
        }
        if text.len() > MAX_LINE_BYTES {
            return Err(fail(line, format!("over {MAX_LINE_BYTES} bytes")));
        }
        let code = text.split('#').next().unwrap_or("");
        let words: Vec<&str> = code.split_ascii_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        match &mut parsed {
            Some(parsed) => parsed
                .statement(&words, start_us, line)
                .map_err(|reason| fail(line, reason))?,
            None => {
                let ["board", name] = words[..] else {
                    return Err(fail(line, "the first statement is board <profile>".into()));
                };
                let profile =
                    Profile::from_name(name).ok_or_else(|| fail(line, unknown("board", name)))?;
                parsed = Some(Parsed {
                    profile,
                    parts: Vec::new(),
                    pins: Vec::new(),
                    reset_at_us: None,
                });
            }
        }
    }
    parsed.ok_or_else(|| fail(0, "no board is named".into()))
}

impl VirtualBoard {
    /// The board a scenario describes, wired and with its faults set.
    pub fn from_scenario(
        text: &str,
        clock: SharedClock,
        options: Options,
    ) -> Result<Self, ScenarioError> {
        let start_us = clock.now_us();
        let parsed = parse(text, start_us)?;
        let mut board = VirtualBoard::new(parsed.profile, clock, options);
        let bus = board.bus();
        for part in parsed.parts {
            bus.attach(part.bus, part.address, part.part, part.plan.faults)
                .map_err(|error| ScenarioError {
                    line: part.line,
                    reason: format!("the part declared here or a fault on it: {error:?}"),
                })?;
        }
        for pin in parsed.pins {
            match pin.input {
                Some(input) => bus.connect(pin.pin, input, pin.plan.faults),
                None => bus.set_pin_faults(pin.pin, pin.plan.faults),
            }
            .map_err(|error| ScenarioError {
                line: pin.line,
                reason: format!("the pin wired here or a fault on it: {error:?}"),
            })?;
        }
        if let Some(at) = parsed.reset_at_us {
            bus.schedule_board_reset(at);
        }
        Ok(board)
    }
}
