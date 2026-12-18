//! # The reference models of `vga-timing`
//!
//! A VGA monitor is told where each picture line begins and where each picture ends by two
//! pulses, `hsync` and `vsync`, and is shown pixels only while `active` is on.  `vga-timing` is
//! the pair of counters that makes those signals: `h` counts the clocks of one line, `v` counts
//! the lines of one frame, and everything else is a function of the pair `(h, v)`.
//!
//! ```text
//!   one line, h = 0 .. h_total - 1          (640x480 at 60 Hz: 640 / 16 / 96 / 48)
//!
//!   h:   0                       h_visible          +front      +sync          h_total-1
//!        |<--------- visible ---------->|<- front ->|<-- sync -->|<--- back --->|
//!   active  ######################################                 (and v < v_visible)
//!   hsync                                            ##############                (asserted)
//!   line_end                                                                    #  (last clock)
//!
//!   one frame = v_total lines, each of h_total clocks:  800 x 525 = 420 000 clocks
//! ```
//!
//! ## The three views of one machine, written three different ways
//!
//! ING05 2.7 says a brick with no historical simulator needs a **second method**, so a copied
//! mistake cannot hide.  This file holds three spellings of the same behaviour, and none of them
//! looks like the netlist (which is an incrementer, a ripple of constant comparators, and a
//! register):
//!
//! | name | form | style | used for |
//! |---|---|---|---|
//! | [`VgaModel`] | `hw_proof::Spec` over `BvDomain` | multiplexers and unsigned compares | the SAT miter and the replay of every counterexample |
//! | [`native`] with [`machine_pins`] / [`machine_next`] | plain `u64` | `if` chains on the two counters | enumeration of every state |
//! | [`frame_pins`] and [`shape`] | plain `u64`, **no counter** | division and remainder of a clock number | the second oracle: part 2 and part 3 of the ING05 2.10 pattern |
//!
//! The first two are **machines**: they hold a state `(h, v)` and compute the next one.  The third
//! is a **closed form**: given only "how many clocks since reset" it says what the pins show, by
//! arithmetic (`t mod h_total`, `t div h_total`), with no state at all.  [`check_sequence`] runs
//! the machine from reset for two whole frames and demands that every pin agrees with the closed
//! form on every clock, and that the run lengths and totals are the ones [`shape`] computes by
//! multiplication.  That is part 2 of the 2.10 pattern: the spec machine, *alone*, makes the frame
//! it is supposed to make.
//!
//! ## What every machine here does (the contract, in one place)
//!
//! * **State** `(h, v)`; `h` has `h_bits` bits and `v` has `v_bits` bits, where `bits(n)` is the
//!   least `w >= 1` with `2^w >= n`.  The state vector is `h | v << h_bits`.
//! * **Reset** is asynchronous in the netlist (`DFF_R`), so with `rst = 1` the pins already show
//!   the reset state `(0, 0)` and the next state is `(0, 0)`.
//! * **Next state, total.**  For *every* `(h, v)`, including values at or above the totals that
//!   the machine never reaches from reset, there is exactly one successor:
//!
//!   ```text
//!   line_end  =  h + 1 >= h_total                  (the last clock of a line, or beyond it)
//!   h'        =  0              if line_end        else  h + 1
//!   v'        =  v              if not line_end
//!             =  0              if line_end and v + 1 >= v_total
//!             =  v + 1          if line_end and v + 1 <  v_total
//!   ```
//!
//!   An out-of-range counter therefore **wraps to 0 at the next line end** instead of counting up
//!   to the top of its register and wrapping there.  No state is a dead end and no state is
//!   unreachable *from* any other except by the counter order.  The twin `5 x 5` has three
//!   out-of-range values per counter (5, 6, 7) so this is exercised by enumeration.
//! * **Pins** (functions of the effective state only, a Moore machine):
//!
//!   ```text
//!   hsync     = (h in [h_visible + h_front, + h_sync))   when h_pos, else its complement
//!   vsync     = (v in [v_visible + v_front, + v_sync))   when v_pos, else its complement
//!   active    = h < h_visible and v < v_visible
//!   line_end  = h + 1 >= h_total
//!   frame_end = line_end and v + 1 >= v_total
//!   ```
//!
//!   `*_pos` is the polarity of the sync pulse: `true` means the pulse is a 1 on a line that
//!   idles at 0.  The default 640x480 at 60 Hz is **negative** (`false`): the pulse is a 0.
//!
//! Ports, in order.  Inputs: `clk` (reads 0, the clock is not a variable), `rst`.  Outputs:
//! `h[h_bits]`, `v[v_bits]`, `hsync`, `vsync`, `active`, `line_end`, `frame_end`.
//!
//! ## The deliberately wrong models (model sabotage, ING05 2.7 and 4.5)
//!
//! [`Fault`] names the five plausible design mistakes of ING05 4.5 and a sixth that only the claims over every state can see.  Each wrong model is run
//! against the *unmutated* netlist and must be rejected with a counterexample that replays.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`: what the receipt's
/// `spec` digest is taken over.  This file imports no other model file.
pub const FILES: &[(&str, &str)] = &[("vga_timing.rs", include_str!("vga_timing.rs"))];

/// The largest line or frame, in clocks.  `4096` covers 1920x1080 at 60 Hz (2200 x 1125) with
/// room to spare, keeps both counters within 12 bits and the whole state within a `u64`.
pub const MAX_TOTAL: u64 = 4096;

/// The shortest visible part of a line or frame (a picture needs at least one pixel).
pub const MIN_VISIBLE: u64 = 1;

/// The shortest sync pulse (a pulse of no length is no pulse).
pub const MIN_SYNC: u64 = 1;

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// Both sync pulses last one clock, whatever the parameters say.
    SyncOneClock,
    /// The front and the back porch are swapped, so each pulse starts at the wrong place.
    PorchesSwapped,
    /// `active` stays on for one clock too long at the right edge of the line (`h <= h_visible`).
    ActiveOffByOne,
    /// `line_end` comes one clock early: it is on at the second to last clock of a line and off
    /// at the last.
    LineEndEarly,
    /// The next state is not the right one in one corner state: the last clock of the last line
    /// stays where it is, a dead end, instead of returning to `(0, 0)`.
    DeadCorner,
    /// The next state is wrong **only at a state the counters never reach from reset**: a counter
    /// that sits one past its total counts on instead of wrapping to 0 at the line end.  It is
    /// invisible under the invariant `h < h_total, v < v_total` (the step claim accepts it) and is
    /// caught only by the claims over every state.  It acts on `h` when the register has a state
    /// `h_total` with a successor that is not 0, and otherwise on `v`.
    OutOfRangeNoWrap,
}

/// One axis of the picture: the four lengths of a line (or of a frame, counted in lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Axis {
    /// Visible clocks (pixels, or lines for the vertical axis).
    pub visible: u64,
    /// Front porch: the quiet clocks between the picture and the sync pulse.
    pub front: u64,
    /// The sync pulse.
    pub sync: u64,
    /// Back porch: the quiet clocks between the pulse and the next picture.
    pub back: u64,
}

impl Axis {
    /// Clocks (or lines) in one period: `visible + front + sync + back`.
    pub fn total(&self) -> u64 {
        self.visible + self.front + self.sync + self.back
    }

    /// The first clock of the sync pulse.
    pub fn sync_start(&self) -> u64 {
        self.visible + self.front
    }

    /// One past the last clock of the sync pulse.
    pub fn sync_end(&self) -> u64 {
        self.visible + self.front + self.sync
    }

    /// Register width of the counter: the least `w >= 1` with `2^w >= total`.
    pub fn bits(&self) -> usize {
        let mut w = 1usize;
        while (1u64 << w) < self.total() {
            w += 1;
        }
        w
    }
}

/// The parameters of a `vga-timing` brick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// The horizontal axis (clocks of a line).
    pub h: Axis,
    /// The vertical axis (lines of a frame).
    pub v: Axis,
    /// `true`: `hsync` is a 1 during the pulse; `false`: it is a 0 (the VGA default).
    pub h_pos: bool,
    /// The same for `vsync`.
    pub v_pos: bool,
}

impl Params {
    /// 640x480 at 60 Hz: 640/16/96/48 clocks and 480/10/2/33 lines, both pulses negative.
    pub fn vga_640x480() -> Params {
        Params {
            h: Axis {
                visible: 640,
                front: 16,
                sync: 96,
                back: 48,
            },
            v: Axis {
                visible: 480,
                front: 10,
                sync: 2,
                back: 33,
            },
            h_pos: false,
            v_pos: false,
        }
    }

    /// Whether the parameters are in the supported range, or why not.
    pub fn check(&self) -> Result<(), String> {
        for (name, a) in [("h", &self.h), ("v", &self.v)] {
            if a.visible < MIN_VISIBLE {
                return Err(format!("{name}_visible is at least {MIN_VISIBLE}"));
            }
            if a.sync < MIN_SYNC {
                return Err(format!("{name}_sync is at least {MIN_SYNC}"));
            }
            let sum = a
                .visible
                .checked_add(a.front)
                .and_then(|s| s.checked_add(a.sync))
                .and_then(|s| s.checked_add(a.back));
            match sum {
                Some(t) if t <= MAX_TOTAL => {}
                _ => return Err(format!("the {name} total is at most {MAX_TOTAL}")),
            }
        }
        Ok(())
    }

    /// Clocks per line.
    pub fn h_total(&self) -> u64 {
        self.h.total()
    }

    /// Lines per frame.
    pub fn v_total(&self) -> u64 {
        self.v.total()
    }

    /// Bits of `h`.
    pub fn h_bits(&self) -> usize {
        self.h.bits()
    }

    /// Bits of `v`.
    pub fn v_bits(&self) -> usize {
        self.v.bits()
    }

    /// Bits of the whole state `h | v << h_bits`.
    pub fn state_bits(&self) -> usize {
        self.h_bits() + self.v_bits()
    }
}

// ---------------------------------------------------------------------------------------------
// The plain-integer machine
// ---------------------------------------------------------------------------------------------

/// What the pins show: the seven outputs, as integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pins {
    /// The horizontal counter.
    pub h: u64,
    /// The vertical counter.
    pub v: u64,
    /// The horizontal sync pin.
    pub hsync: bool,
    /// The vertical sync pin.
    pub vsync: bool,
    /// Whether this clock is inside the picture.
    pub active: bool,
    /// Whether this is the last clock of a line.
    pub line_end: bool,
    /// Whether this is the last clock of a frame.
    pub frame_end: bool,
}

/// The pins in the state `(h, v)`, by `if` chains on the two counters (the state-machine form).
/// Total: any `(h, v)` has pins.
pub fn machine_pins(p: &Params, h: u64, v: u64) -> Pins {
    debug_assert!(p.check().is_ok(), "machine_pins: parameters out of range");
    let mut hsync_in = false;
    if h >= p.h.sync_start() && h < p.h.sync_end() {
        hsync_in = true;
    }
    let mut vsync_in = false;
    if v >= p.v.sync_start() && v < p.v.sync_end() {
        vsync_in = true;
    }
    let line_end = h + 1 >= p.h_total();
    Pins {
        h,
        v,
        hsync: if p.h_pos { hsync_in } else { !hsync_in },
        vsync: if p.v_pos { vsync_in } else { !vsync_in },
        active: h < p.h.visible && v < p.v.visible,
        line_end,
        frame_end: line_end && v + 1 >= p.v_total(),
    }
}

/// The successor of `(h, v)`.  **Total**: the answer is defined for every pair, see the module
/// documentation.
pub fn machine_next(p: &Params, h: u64, v: u64) -> (u64, u64) {
    debug_assert!(p.check().is_ok(), "machine_next: parameters out of range");
    if h + 1 >= p.h_total() {
        if v + 1 >= p.v_total() {
            (0, 0)
        } else {
            (0, v + 1)
        }
    } else {
        (h + 1, v)
    }
}

/// The plain-integer form of the whole machine as a closure over the native ports
/// (`inputs = [clk, rst]`, `state = h | v << h_bits`).  It never touches `BvDomain`.
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    debug_assert!(p.check().is_ok(), "native: parameters out of range");
    let hb = p.h_bits();
    let state_mask = (1u64 << p.state_bits()) - 1;
    let h_mask = (1u64 << hb) - 1;
    move |io: &NativeIo| {
        let rst = io.inputs.get(1).copied().unwrap_or(0) & 1;
        let state = io.state & state_mask;
        let eff = if rst == 1 { 0 } else { state };
        let pins = machine_pins(&p, eff & h_mask, eff >> hb);
        let (nh, nv) = machine_next(&p, state & h_mask, state >> hb);
        let next = if rst == 1 { 0 } else { nh | (nv << hb) };
        NativeOut {
            outputs: vec![
                pins.h,
                pins.v,
                u64::from(pins.hsync),
                u64::from(pins.vsync),
                u64::from(pins.active),
                u64::from(pins.line_end),
                u64::from(pins.frame_end),
            ],
            next,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The closed form: no counter anywhere below this line
// ---------------------------------------------------------------------------------------------

/// What the pins show `t` clocks after reset, by arithmetic only: the line position is `t` modulo
/// the line length, the line number is `t` divided by it, modulo the frame length.  No state, no
/// loop.  A pulse is "the distance since its first clock is less than its length", with the
/// subtraction allowed to wrap (so before the first clock the distance is huge and the answer is no).
pub fn frame_pins(p: &Params, t: u64) -> Pins {
    debug_assert!(p.check().is_ok(), "frame_pins: parameters out of range");
    // The raw fields only: none of the `Axis` helpers (`total`, `sync_start`, `sync_end`) is used,
    // so a wrong helper cannot make the machine and the closed form agree on a wrong picture.
    let line = p.h.visible + p.h.front + p.h.sync + p.h.back;
    let frame = p.v.visible + p.v.front + p.v.sync + p.v.back;
    let x = t % line;
    let y = (t / line) % frame;
    let hsync_in = x.wrapping_sub(p.h.visible + p.h.front) < p.h.sync;
    let vsync_in = y.wrapping_sub(p.v.visible + p.v.front) < p.v.sync;
    Pins {
        h: x,
        v: y,
        hsync: hsync_in == p.h_pos,
        vsync: vsync_in == p.v_pos,
        active: x < p.h.visible && y < p.v.visible,
        line_end: x == line - 1,
        frame_end: x == line - 1 && y == frame - 1,
    }
}

/// The totals of one frame, by multiplication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Clocks in one frame: `h_total * v_total` (800 x 525 = 420 000 for 640x480 at 60 Hz).
    pub clocks: u64,
    /// Clocks `hsync` is asserted in one line: `h_sync`.
    pub hsync_run: u64,
    /// Separate `hsync` pulses in one frame: one per line, `v_total`.
    pub hsync_pulses: u64,
    /// Clocks `vsync` is asserted in one frame: `v_sync` lines of `h_total` clocks.
    pub vsync_clocks: u64,
    /// Clocks with `active` on in one frame: `h_visible * v_visible`.
    pub active_clocks: u64,
    /// Clocks with `line_end` on in one frame: `v_total`.
    pub line_ends: u64,
    /// Clocks with `frame_end` on in one frame: 1.
    pub frame_ends: u64,
}

/// The closed-form [`Shape`] of a frame.
pub fn shape(p: &Params) -> Shape {
    debug_assert!(p.check().is_ok(), "shape: parameters out of range");
    Shape {
        clocks: p.h_total() * p.v_total(),
        hsync_run: p.h.sync,
        hsync_pulses: p.v_total(),
        vsync_clocks: p.v.sync * p.h_total(),
        active_clocks: p.h.visible * p.v.visible,
        line_ends: p.v_total(),
        frame_ends: 1,
    }
}

/// What [`check_sequence`] saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceReport {
    /// Clocks compared (two frames).
    pub clocks: u64,
    /// The frame the machine produced.
    pub observed: Shape,
}

/// What the machine's waveform shows along one axis, measured by position on the waveform alone:
/// the clock (or line) where the picture ends (`active` falls), where the sync pulse is first
/// asserted, one past where it is last asserted, and the last clock (or line) of the period.
pub struct AxisTrace {
    /// `(active, sync asserted)` per clock (horizontal: along line 0) or per line (vertical: at
    /// the first clock of each line).
    pub samples: Vec<(bool, bool)>,
    /// The index of the sample at which `line_end` (horizontal) or `frame_end` (vertical) is on.
    pub end: Option<usize>,
}

impl AxisTrace {
    /// Check the shape of this axis against its four lengths, **from the waveform**: the picture is
    /// `visible` long; the clocks between `active` falling and the sync pulse asserting are the
    /// front porch; the pulse is `sync` long; the clocks between the pulse deasserting and the end
    /// pin (counting the end pin's own clock) are the back porch; and the period is the sum.
    pub fn check(&self, name: &str, a: &Axis) -> Result<(), String> {
        let first = |f: &dyn Fn(&(bool, bool)) -> bool| self.samples.iter().position(f);
        let fell = first(&|s| !s.0).ok_or(format!("{name}: active never falls"))?;
        let up = first(&|s| s.1).ok_or(format!("{name}: the sync pulse never asserts"))?;
        let last = self
            .samples
            .iter()
            .rposition(|s| s.1)
            .ok_or(format!("{name}: the sync pulse never asserts"))?;
        let end = self.end.ok_or(format!("{name}: the end pin never rises"))?;
        let (fell, up, down, end) = (fell as u64, up as u64, last as u64 + 1, end as u64);
        let seen = [
            ("visible", fell, a.visible),
            ("front porch", up - fell.min(up), a.front),
            ("sync length", down - up, a.sync),
            ("back porch", (end + 1).saturating_sub(down), a.back),
            ("period", end + 1, a.visible + a.front + a.sync + a.back),
        ];
        for (what, got, want) in seen {
            if got != want || (what == "front porch" && up < fell) {
                return Err(format!(
                    "{name} {what}: the waveform shows {got}, the parameters say {want}"
                ));
            }
        }
        Ok(())
    }
}

/// Part 2 of the ING05 2.10 pattern: run the **machine** from reset for two whole frames and
/// require that
///
/// 1. every pin on every clock equals the closed form [`frame_pins`], which is written from the raw
///    lengths and shares no helper with the machine;
/// 2. the machine's own counts of asserted clocks, pulses and run lengths in one frame equal
///    [`shape`] (so `800 x 525` totals come out as multiplication gives them), in both frames;
/// 3. read off the machine's **waveform** on both axes (not from any formula), the picture is
///    `visible` long, the clocks between `active` falling and the pulse asserting are `front`, the
///    pulse is `sync` long, and the clocks from the pulse deasserting to the `line_end` or
///    `frame_end` clock (itself counted) are `back` (GPU00 7.5 T3 and T-c);
/// 4. after exactly two frames the machine is back in `(0, 0)`, so the frame is a true period.
///
/// This checks the model, never a netlist.  An `Err` names the first clock that disagreed.
pub fn check_sequence(p: &Params) -> Result<SequenceReport, String> {
    p.check()?;
    let want = shape(p);
    let (mut h, mut v) = (0u64, 0u64);
    let mut t = 0u64;
    let mut observed = want;
    for frame in 0..2u64 {
        let mut seen = Shape {
            clocks: 0,
            hsync_run: 0,
            hsync_pulses: 0,
            vsync_clocks: 0,
            active_clocks: 0,
            line_ends: 0,
            frame_ends: 0,
        };
        let mut run = 0u64;
        let mut longest = 0u64;
        let mut hsync_was_on = false;
        // The waveform: line 0 clock by clock, and the first clock of every line.
        let mut across = AxisTrace {
            samples: Vec::new(),
            end: None,
        };
        let mut down = AxisTrace {
            samples: Vec::new(),
            end: None,
        };
        let mut lines_done = 0usize;
        let mut line_start = true;
        for _ in 0..want.clocks {
            let pins = machine_pins(p, h, v);
            let closed = frame_pins(p, t);
            if pins != closed {
                return Err(format!(
                    "clock {t} (frame {frame}): the machine shows {pins:?}, the closed form {closed:?}"
                ));
            }
            seen.clocks += 1;
            let asserted = pins.hsync == p.h_pos;
            if lines_done == 0 && across.end.is_none() {
                across.samples.push((pins.active, asserted));
                if pins.line_end {
                    across.end = Some(across.samples.len() - 1);
                }
            }
            if line_start {
                down.samples.push((pins.active, pins.vsync == p.v_pos));
                line_start = false;
            }
            if pins.frame_end {
                down.end = Some(lines_done);
            }
            if pins.line_end {
                lines_done += 1;
                line_start = true;
            }
            if asserted {
                run += 1;
                longest = longest.max(run);
                if !hsync_was_on {
                    seen.hsync_pulses += 1;
                }
            } else {
                run = 0;
            }
            hsync_was_on = asserted;
            seen.vsync_clocks += u64::from(pins.vsync == p.v_pos);
            seen.active_clocks += u64::from(pins.active);
            seen.line_ends += u64::from(pins.line_end);
            seen.frame_ends += u64::from(pins.frame_end);
            (h, v) = machine_next(p, h, v);
            t += 1;
        }
        seen.hsync_run = longest;
        // The pulse count above counts rising edges of the asserted level inside the frame; a
        // pulse that runs across the frame boundary is not possible here because the pulse ends
        // before the line does (`sync_end <= h_total`).
        if seen != want {
            return Err(format!(
                "frame {frame}: the machine made {seen:?}, the closed form says {want:?}"
            ));
        }
        across
            .check("horizontal", &p.h)
            .map_err(|e| format!("frame {frame}: {e}"))?;
        down.check("vertical", &p.v)
            .map_err(|e| format!("frame {frame}: {e}"))?;
        observed = seen;
    }
    if (h, v) != (0, 0) {
        return Err(format!(
            "after two frames the machine is at ({h}, {v}), not (0, 0)"
        ));
    }
    Ok(SequenceReport {
        clocks: t,
        observed,
    })
}

// ---------------------------------------------------------------------------------------------
// The `BvDomain` form (the SAT miter's specification)
// ---------------------------------------------------------------------------------------------

/// `x < k` for a counter `x` of `bits` bits and a constant `k` that may equal `2^bits`: both are
/// widened by one bit so the constant always fits.
fn below<D: BvDomain>(d: &mut D, x: &D::V, bits: usize, k: u64) -> D::V {
    let zero = d.constant(1, 0);
    let wide = d.concat(&zero, x);
    let limit = d.constant(bits + 1, u128::from(k));
    d.ult(&wide, &limit)
}

/// `lo <= x < hi`.
fn between<D: BvDomain>(d: &mut D, x: &D::V, bits: usize, lo: u64, hi: u64) -> D::V {
    let under_hi = below(d, x, bits, hi);
    let under_lo = below(d, x, bits, lo);
    let at_least_lo = d.not(&under_lo);
    d.and(&under_hi, &at_least_lo)
}

/// The `BvDomain` model of `vga-timing` (see the module documentation).
#[derive(Clone, Copy, Debug)]
pub struct VgaModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl VgaModel {
    /// The right model.
    pub fn new(p: Params) -> VgaModel {
        debug_assert!(p.check().is_ok(), "VgaModel: parameters out of range");
        VgaModel {
            p,
            fault: Fault::None,
        }
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> VgaModel {
        debug_assert!(p.check().is_ok(), "VgaModel: parameters out of range");
        VgaModel { p, fault }
    }

    /// The sync window `[start, end)` of an axis under the model's fault.
    fn window(&self, a: &Axis) -> (u64, u64) {
        let mut start = a.sync_start();
        let mut len = a.sync;
        if self.fault == Fault::PorchesSwapped {
            start = a.visible + a.back;
        }
        if self.fault == Fault::SyncOneClock {
            len = 1;
        }
        (start, start + len)
    }
}

impl Spec for VgaModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let p = &self.p;
        debug_assert!(p.check().is_ok(), "VgaModel::eval: parameters out of range");
        let (hb, vb) = (p.h_bits(), p.v_bits());
        let n = hb + vb;
        let rst = &io.inputs[1];

        // Outputs read the *effective* state: an asynchronous reset shows (0, 0) at once.
        let zero_state = d.constant(n, 0);
        let eff = d.mux(rst, &zero_state, &io.state);
        let h = d.slice(&eff, hb - 1, 0);
        let v = d.slice(&eff, n - 1, hb);

        let (hs, he) = self.window(&p.h);
        let (vs, ve) = self.window(&p.v);
        let h_in = between(d, &h, hb, hs, he);
        let v_in = between(d, &v, vb, vs, ve);
        let hsync = if p.h_pos { h_in } else { d.not(&h_in) };
        let vsync = if p.v_pos { v_in } else { d.not(&v_in) };

        let h_visible = if self.fault == Fault::ActiveOffByOne {
            p.h.visible + 1
        } else {
            p.h.visible
        };
        let h_vis = below(d, &h, hb, h_visible);
        let v_vis = below(d, &v, vb, p.v.visible);
        let active = d.and(&h_vis, &v_vis);

        // line_end: h + 1 >= h_total, that is, not (h < h_total - 1).  The wrong model raises it
        // one clock early instead: on the second to last clock only, and not on the last.
        let line_end = if self.fault == Fault::LineEndEarly {
            let early = d.constant(hb, u128::from(p.h_total() - 2));
            d.eq(&h, &early)
        } else {
            let before_le = below(d, &h, hb, p.h_total() - 1);
            d.not(&before_le)
        };
        let before_last_h = below(d, &h, hb, p.h_total() - 1);
        let h_end = d.not(&before_last_h);
        let before_last_v = below(d, &v, vb, p.v_total() - 1);
        let v_end = d.not(&before_last_v);
        let frame_end = d.and(&h_end, &v_end);

        // The next state, from the raw state.
        let raw_h = d.slice(&io.state, hb - 1, 0);
        let raw_v = d.slice(&io.state, n - 1, hb);
        let below_h = below(d, &raw_h, hb, p.h_total() - 1);
        let h_last = d.not(&below_h);
        let below_v = below(d, &raw_v, vb, p.v_total() - 1);
        let v_last = d.not(&below_v);
        let zero_h = d.constant(hb, 0);
        let zero_v = d.constant(vb, 0);
        let one_h = d.constant(hb, 1);
        let one_v = d.constant(vb, 1);
        let h_plus = d.add(&raw_h, &one_h);
        let next_h = d.mux(&h_last, &zero_h, &h_plus);
        let v_plus = d.add(&raw_v, &one_v);
        let v_wrapped = d.mux(&v_last, &zero_v, &v_plus);
        let next_v = d.mux(&h_last, &v_wrapped, &raw_v);
        let (mut next_h, mut next_v) = (next_h, next_v);
        if self.fault == Fault::OutOfRangeNoWrap {
            // The state one past the total, where it exists and counting on changes the answer.
            if p.h_total() + 1 < (1u64 << hb) {
                let at = d.constant(hb, u128::from(p.h_total()));
                let here = d.eq(&raw_h, &at);
                next_h = d.mux(&here, &h_plus, &next_h);
            } else if p.v_total() + 1 < (1u64 << vb) {
                let at = d.constant(vb, u128::from(p.v_total()));
                let here = d.eq(&raw_v, &at);
                let here = d.and(&here, &h_last);
                next_v = d.mux(&here, &v_plus, &next_v);
            }
        }
        let mut stepped = d.concat(&next_v, &next_h);
        if self.fault == Fault::DeadCorner {
            let h_top = d.constant(hb, u128::from(p.h_total() - 1));
            let v_top = d.constant(vb, u128::from(p.v_total() - 1));
            let at_h = d.eq(&raw_h, &h_top);
            let at_v = d.eq(&raw_v, &v_top);
            let corner = d.and(&at_h, &at_v);
            stepped = d.mux(&corner, &io.state, &stepped);
        }
        let next = d.mux(rst, &zero_state, &stepped);

        SpecOut {
            outputs: vec![h, v, hsync, vsync, active, line_end, frame_end],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1 (port 0 is the clock).
#[derive(Clone, Copy, Debug)]
pub struct VgaRst;

impl Pred for VgaRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The invariant `Inv(s) = h < h_total and v < v_total`: the counters are inside their lines.
/// It is a predicate over state bits only.  The machine reaches no other state from reset.
#[derive(Clone, Copy, Debug)]
pub struct VgaInRange {
    /// The parameters.
    pub p: Params,
}

impl Pred for VgaInRange {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p = &self.p;
        debug_assert!(p.check().is_ok(), "VgaInRange: parameters out of range");
        let (hb, vb) = (p.h_bits(), p.v_bits());
        let h = d.slice(&io.state, hb - 1, 0);
        let v = d.slice(&io.state, hb + vb - 1, hb);
        let h_ok = below(d, &h, hb, p.h_total());
        let v_ok = below(d, &v, vb, p.v_total());
        d.and(&h_ok, &v_ok)
    }
}
