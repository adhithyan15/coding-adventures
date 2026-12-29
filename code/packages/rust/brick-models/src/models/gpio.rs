//! # The reference models of `gpio`
//!
//! A port with a small register map:
//!
//! | reg_addr | read | write (`sel & we`) |
//! |---|---|---|
//! | 0 | OUT, the latch (never the pin) | OUT |
//! | 1 | DIR, or 0 when there is no direction register | DIR |
//! | 2 | IN: the pin as it was two clocks ago | nothing |
//! | 3 | 0 | nothing |
//!
//! `pin_out` is OUT; `pin_oe` is DIR (0 means input) or all ones without a direction register.
//! Reset clears OUT, DIR and both synchroniser stages, so every pin starts as an input.
//!
//! ## Three views
//!
//! | name | form | style |
//! |---|---|---|
//! | [`GpioModel`] | `Spec` over `BvDomain` | one-hot address decode, AND/OR read mux, shift-register synchroniser |
//! | [`native`] | plain `u64` | `match` on the address |
//! | [`PortFile`] | an object with named registers and a queue of pin values | the port-file oracle |
//!
//! State (flop order): OUT, DIR (only when `dir`), stage one, stage two, `w` bits each.
//! Ports, in order.  Inputs: `clk`, `rst`, `sel`, `we`, `reg_addr[2]`, `wdata[w]`, `pin_in[w]`.
//! Outputs: `rdata[w]`, `pin_out[w]`, `pin_oe[w]`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};
use std::collections::VecDeque;

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("gpio.rs", include_str!("gpio.rs"))];

/// The widest port.
pub const MAX_WIDTH: u64 = 16;

/// The parameters of a `gpio`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Pins.
    pub width: u64,
    /// Whether there is a per-pin direction register.
    pub dir: bool,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_WIDTH).contains(&self.width) {
            return Err(format!("width is 1 to {MAX_WIDTH}"));
        }
        Ok(())
    }

    /// State bits.
    pub fn state_bits(&self) -> usize {
        (if self.dir { 4 } else { 3 }) * self.width as usize
    }

    /// The `width` low bits set.  **Refuses** (panics, in release too) parameters that fail
    /// [`Params::check`]: a shift by 64 or more would wrap and give a wrong mask.
    fn mask(&self) -> u64 {
        assert!(
            self.check().is_ok(),
            "Params::mask: parameters out of range"
        );
        (1u64 << self.width) - 1
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// A write happens when `we` is 0 instead of 1.
    WriteEnableInverted,
    /// `rst` is ignored.
    ResetMissing,
    /// Reading OUT returns the raw pin instead of the latch.
    ReadbackReturnsPin,
    /// `pin_oe` is inverted: 0 means output.
    DirectionInverted,
    /// IN reads the raw pin, bypassing the synchroniser.
    PinDirect,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct GpioModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl GpioModel {
    /// The right model.
    pub fn new(p: Params) -> GpioModel {
        GpioModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> GpioModel {
        assert!(p.check().is_ok(), "GpioModel: parameters out of range");
        GpioModel { p, fault }
    }
}

/// `v` AND a 1-bit enable copied onto every bit of `v`.
fn gate<D: BvDomain>(d: &mut D, w: usize, mask: u64, enable: &D::V, v: &D::V) -> D::V {
    let ones = d.constant(w, u128::from(mask));
    let zero = d.constant(w, 0);
    let copied = d.mux(enable, &ones, &zero);
    d.and(v, &copied)
}

impl Spec for GpioModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let w = self.p.width as usize;
        let mask = self.p.mask();
        let n = self.p.state_bits();
        let rst = &io.inputs[1];
        let sel = io.inputs[2].clone();
        let mut we = io.inputs[3].clone();
        if self.fault == Fault::WriteEnableInverted {
            we = d.not(&we);
        }
        let addr = io.inputs[4].clone();
        let wdata = io.inputs[5].clone();
        let pin = io.inputs[6].clone();

        let zero_state = d.constant(n, 0);
        let clear = self.fault != Fault::ResetMissing;
        let state = if clear {
            d.mux(rst, &zero_state, &io.state)
        } else {
            io.state.clone()
        };
        let out = d.slice(&state, w - 1, 0);
        let dir = if self.p.dir {
            d.slice(&state, 2 * w - 1, w)
        } else {
            d.constant(w, 0)
        };
        let line_lo = if self.p.dir { 2 * w } else { w };
        let line = d.slice(&state, line_lo + 2 * w - 1, line_lo);
        let seen = d.slice(&line, 2 * w - 1, w);

        // One-hot register select.
        let is = |d: &mut D, k: u128| {
            let c = d.constant(2, k);
            d.eq(&addr, &c)
        };
        let (at_out, at_dir, at_in) = (is(d, 0), is(d, 1), is(d, 2));
        let out_read = if self.fault == Fault::ReadbackReturnsPin {
            pin.clone()
        } else {
            out.clone()
        };
        let in_read = if self.fault == Fault::PinDirect {
            pin.clone()
        } else {
            seen
        };
        let r0 = gate(d, w, mask, &at_out, &out_read);
        let r1 = gate(d, w, mask, &at_dir, &dir);
        let r2 = gate(d, w, mask, &at_in, &in_read);
        let r01 = d.or(&r0, &r1);
        let rdata = d.or(&r01, &r2);

        let mut pin_oe = if self.p.dir {
            dir.clone()
        } else {
            d.constant(w, u128::from(mask))
        };
        if self.fault == Fault::DirectionInverted {
            pin_oe = d.not(&pin_oe);
        }

        // The next state: written registers take `wdata`, the delay line shifts.
        let write = d.and(&sel, &we);
        let w_out = d.and(&write, &at_out);
        let out_new = d.mux(&w_out, &wdata, &out);
        let long = d.concat(&line, &pin);
        let line_new = d.slice(&long, 2 * w - 1, 0);
        let mut next = if self.p.dir {
            let w_dir = d.and(&write, &at_dir);
            let dir_new = d.mux(&w_dir, &wdata, &dir);
            let low = d.concat(&dir_new, &out_new);
            d.concat(&line_new, &low)
        } else {
            d.concat(&line_new, &out_new)
        };
        if clear {
            next = d.mux(rst, &zero_state, &next);
        }

        SpecOut {
            outputs: vec![rdata, out, pin_oe],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct GpioRst;

impl Pred for GpioRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form.
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    assert!(p.check().is_ok(), "native: parameters out of range");
    let mask = p.mask();
    let w = p.width;
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let rst = at(1) & 1 == 1;
        let (sel, we, addr) = (at(2) & 1 == 1, at(3) & 1 == 1, at(4) & 3);
        let (wdata, pin) = (at(5) & mask, at(6) & mask);
        let field = |k: u64| (io.state >> (k * w)) & mask;
        let line_at = if p.dir { 2 } else { 1 };
        let (mut out, mut dir, mut s1, mut s2) = (
            field(0),
            if p.dir { field(1) } else { 0 },
            field(line_at),
            field(line_at + 1),
        );
        if rst {
            (out, dir, s1, s2) = (0, 0, 0, 0);
        }
        let rdata = match addr {
            0 => out,
            1 => dir,
            2 => s2,
            _ => 0,
        };
        let pin_oe = if p.dir { dir } else { mask };
        let outputs = vec![rdata, out, pin_oe];
        let next = if rst {
            0
        } else {
            let mut o = out;
            let mut r = dir;
            if sel && we {
                match addr {
                    0 => o = wdata,
                    1 => r = wdata,
                    _ => {}
                }
            }
            let head = if p.dir { o | (r << w) } else { o };
            head | (pin << (line_at * w)) | (s1 << ((line_at + 1) * w))
        };
        NativeOut { outputs, next }
    }
}

/// The port-file oracle: named registers and a two-entry queue of pin values, driven one access
/// at a time.  It has no state vector and no bit slicing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortFile {
    p: Params,
    out: u64,
    dir: u64,
    queue: VecDeque<u64>,
}

impl PortFile {
    /// A freshly reset port.
    pub fn new(p: Params) -> PortFile {
        assert!(p.check().is_ok(), "PortFile: parameters out of range");
        PortFile {
            p,
            out: 0,
            dir: 0,
            queue: VecDeque::from([0, 0]),
        }
    }

    /// Reset (asynchronous): everything clear.
    pub fn reset(&mut self) {
        *self = PortFile::new(self.p);
    }

    /// The value a read of register `addr` returns now.
    pub fn read(&self, addr: u8) -> u64 {
        match addr {
            0 => self.out,
            1 => self.dir,
            2 => self.queue.front().copied().unwrap_or(0),
            _ => 0,
        }
    }

    /// The pins: `(pin_out, pin_oe)`.
    pub fn pins(&self) -> (u64, u64) {
        let oe = if self.p.dir { self.dir } else { self.p.mask() };
        (self.out, oe)
    }

    /// One rising edge with a bus access and the pin value present.
    pub fn clock(&mut self, write: Option<(u8, u64)>, pin: u64) {
        match write {
            Some((0, v)) => self.out = v & self.p.mask(),
            Some((1, v)) if self.p.dir => self.dir = v & self.p.mask(),
            _ => {}
        }
        self.queue.pop_front();
        self.queue.push_back(pin & self.p.mask());
    }
}
