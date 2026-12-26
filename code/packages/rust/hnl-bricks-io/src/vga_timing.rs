//! `vga-timing`: the line and frame counters of a VGA signal.
//!
//! A VGA monitor draws one picture line for every `h_total` clocks and one picture for every
//! `v_total` lines.  Two counters do all the work: `h` counts clocks along a line, `v` counts
//! lines down the frame, and each output pin is a window on one of them.
//!
//! ```text
//!        clk ─────────────┐
//!        rst ──────┐      │
//!                  ▼      ▼
//!   ┌───────────────────────────────┐
//!   │ h: 0 .. h_total-1, wraps ─────┼──► h        ┌─ h in [vis+front, +sync)  ► hsync
//!   │                  │ h_last     │             ├─ v in [vis+front, +sync)  ► vsync
//!   │ v: 0 .. v_total-1, steps once ┼──► v        ├─ h < h_vis and v < v_vis  ► active
//!   │    per line, wraps            │             ├─ h_last                   ► line_end
//!   └───────────────────────────────┘             └─ h_last and v_last        ► frame_end
//! ```
//!
//! ## One line, 640x480 at 60 Hz (`h_visible/front/sync/back` = 640/16/96/48)
//!
//! ```text
//!   h:    0            639 640      655 656         751 752        799
//!         |<-- visible -->|<- front ->|<--- sync --->|<--- back --->|
//!   active   ############
//!   hsync    ################################      ##################   (negative pulse: a 0)
//!   line_end                                                         #
//! ```
//!
//! The same shape, vertically, counts lines (480/10/2/33) and so 800 x 525 = 420 000 clocks make
//! one frame.
//!
//! ## The next state is total
//!
//! Every pair `(h, v)` has exactly one successor, including pairs the counters never reach from
//! reset (when a total is not a power of two a register holds values above it).  The rule:
//!
//! ```text
//!   h_last = (h >= h_total - 1)        -- "the last clock of the line, or beyond it"
//!   h' = 0        if h_last else h + 1
//!   v' = v        if not h_last
//!      = 0        if h_last and v >= v_total - 1
//!      = v + 1    if h_last and v <  v_total - 1
//! ```
//!
//! so an out-of-range counter **wraps to 0 at the next line end** rather than counting on to the
//! top of its register.  The comparison is `>=`, not `==`, and that is the whole difference.  It
//! costs one chain of constant compares per counter and buys: no state is a dead end, and the
//! brick equals its specification on *all* `2^(h_bits + v_bits)` states, not only the reachable ones.
//!
//! ## What it is built from
//!
//! `h` is an incrementer (carry-in 1) whose result is replaced by 0 when `h_last`; `v` is an
//! incrementer whose carry-in is `h_last` (so it holds between line ends) and whose result is
//! replaced by 0 when `h_last and v_last`.  Both feed `DFF_R` registers.  That is the whole
//! datapath, the same cells as `hnl_bricks_mem::up_counter` with the load value tied to 0; the
//! sync, active and end pins are constant comparators on the two counters.
//!
//! ## Parameters and the module name
//!
//! The module name carries **every** parameter (`vga_timing_h640_16_96_48_v480_10_2_33_p00`), so
//! two configurations coexist in one netlist and ING05 2.3's injective-naming rule holds.
//! `p<h><v>` is the polarity of each pulse: `0` = negative (the pulse is a 0, the VGA default),
//! `1` = positive.
//!
//! Ports.  Inputs: `clk`, `rst`.  Outputs, in order: `h[h_bits]`, `v[v_bits]`, `hsync`, `vsync`,
//! `active`, `line_end`, `frame_end`.  All flip-flops are `DFF_R` (asynchronous reset to 0), so
//! with `rst = 1` the pins already show the reset state `(0, 0)`.

use hnl_bricks_comb::{clog2, incrementer};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The largest line or frame, in clocks (or lines).  4096 covers 1920x1080 at 60 Hz.
pub const VGA_MAX_TOTAL: usize = 4096;

/// One axis of the picture, the four lengths of a line (or of a frame, counted in lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VgaAxis {
    /// Visible clocks (at least 1).
    pub visible: usize,
    /// Front porch (may be 0).
    pub front: usize,
    /// Sync pulse length (at least 1).
    pub sync: usize,
    /// Back porch (may be 0).
    pub back: usize,
}

impl VgaAxis {
    /// The period: `visible + front + sync + back`, or `None` if the sum overflows.
    pub fn total(&self) -> Option<usize> {
        self.visible
            .checked_add(self.front)?
            .checked_add(self.sync)?
            .checked_add(self.back)
    }

    /// Whether the four lengths are in range: `visible >= 1`, `sync >= 1`, total at most
    /// [`VGA_MAX_TOTAL`] (and no overflow).
    pub fn is_valid(&self) -> bool {
        self.visible >= 1 && self.sync >= 1 && self.total().is_some_and(|t| t <= VGA_MAX_TOTAL)
    }
}

/// The parameters of one `vga-timing` brick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VgaTimingCfg {
    /// Clocks of a line.
    pub h: VgaAxis,
    /// Lines of a frame.
    pub v: VgaAxis,
    /// `true`: `hsync` is a 1 during its pulse; `false`: a 0 (the VGA default).
    pub h_sync_high: bool,
    /// The same for `vsync`.
    pub v_sync_high: bool,
}

impl VgaTimingCfg {
    /// 640x480 at 60 Hz: 640/16/96/48 and 480/10/2/33, 800 x 525 clocks per frame, both pulses
    /// negative.
    pub fn vga_640x480() -> VgaTimingCfg {
        VgaTimingCfg {
            h: VgaAxis {
                visible: 640,
                front: 16,
                sync: 96,
                back: 48,
            },
            v: VgaAxis {
                visible: 480,
                front: 10,
                sync: 2,
                back: 33,
            },
            h_sync_high: false,
            v_sync_high: false,
        }
    }

    /// Whether both axes are in range.
    pub fn is_valid(&self) -> bool {
        self.h.is_valid() && self.v.is_valid()
    }

    /// Bits of `h`: the least `w >= 1` with `2^w >= h_total` (`None` for an invalid axis).
    pub fn h_bits(&self) -> Option<usize> {
        axis_bits(&self.h)
    }

    /// Bits of `v`.
    pub fn v_bits(&self) -> Option<usize> {
        axis_bits(&self.v)
    }
}

fn axis_bits(a: &VgaAxis) -> Option<usize> {
    if !a.is_valid() {
        return None;
    }
    Some(clog2(a.total()?).max(1))
}

/// The handles of a built `vga-timing`.
#[derive(Clone, Debug)]
pub struct VgaTimingOut {
    /// The line counter.
    pub h: Bus,
    /// The line number.
    pub v: Bus,
    /// The horizontal sync pin.
    pub hsync: Sig,
    /// The vertical sync pin.
    pub vsync: Sig,
    /// 1 while the clock is inside the picture.
    pub active: Sig,
    /// 1 on the last clock of a line.
    pub line_end: Sig,
    /// 1 on the last clock of a frame.
    pub frame_end: Sig,
}

/// `x >= k` for the constant `k`, as a chain of gates from the low bit up.
///
/// ```text
///   at bit i, with r = "the bits below i of x are >= the bits below i of k":
///     k_i = 1:  r' = x_i AND r        (x_i = 0 loses, x_i = 1 ties and defers to r)
///     k_i = 0:  r' = x_i OR  r        (x_i = 1 wins, x_i = 0 ties and defers to r)
///   start r = 1 (two empty suffixes are equal, so "at least").
/// ```
///
/// A constant that does not fit in `x`'s width (`k >= 2^w`) is never reached, so the answer is the
/// constant 0.  `None` stands for "the constant 1" while a chain has not met a 1 bit of `k` yet,
/// which keeps the logic free of gates that only combine constants.
fn at_least_const(b: &mut NetlistBuilder, x: &Bus, k: usize) -> Sig {
    let w = x.len();
    if w < usize::BITS as usize && k >> w != 0 {
        return b.konst(false);
    }
    let mut r: Option<Sig> = None;
    for (i, &xi) in x.iter().enumerate() {
        let bit = i < usize::BITS as usize && (k >> i) & 1 == 1;
        r = if bit {
            Some(match r {
                None => xi,
                Some(r) => b.and(xi, r),
            })
        } else {
            r.map(|r| b.or(xi, r))
        };
    }
    match r {
        Some(r) => r,
        None => b.konst(true),
    }
}

/// `lo <= x < hi` for constants.
fn within(b: &mut NetlistBuilder, x: &Bus, lo: usize, hi: usize) -> Sig {
    let from = at_least_const(b, x, lo);
    let past = at_least_const(b, x, hi);
    let before = b.not(past);
    b.and(from, before)
}

fn module_name(cfg: &VgaTimingCfg) -> String {
    format!(
        "vga_timing_h{}_{}_{}_{}_v{}_{}_{}_{}_p{}{}",
        cfg.h.visible,
        cfg.h.front,
        cfg.h.sync,
        cfg.h.back,
        cfg.v.visible,
        cfg.v.front,
        cfg.v.sync,
        cfg.v.back,
        u8::from(cfg.h_sync_high),
        u8::from(cfg.v_sync_high),
    )
}

/// Validate `cfg` and reserve its cell budget, before anything is built.  `None` after a
/// failure recorded on `b`.
fn vga_check(b: &mut NetlistBuilder, cfg: &VgaTimingCfg) -> Option<(usize, usize)> {
    let (Some(hb), Some(vb)) = (cfg.h_bits(), cfg.v_bits()) else {
        b.fail(BuildError::BadParameter(format!(
            "vga_timing needs visible >= 1, sync >= 1 and each total at most {VGA_MAX_TOTAL}"
        )));
        return None;
    };
    // Flops, two up-counters, and about eight constant compares of at most `w` gates each.
    let cells = hb
        .checked_add(vb)
        .and_then(|w| w.checked_mul(24))
        .and_then(|c| c.checked_add(32));
    if !b.check_width("vga_timing h", hb) || !b.check_width("vga_timing v", vb) || !b.budget(cells)
    {
        return None;
    }
    Some((hb, vb))
}

/// Build `vga-timing` inline into `b`.  Returns `None`, with the reason recorded on `b`, if the
/// parameters are out of range.
///
/// ```text
///   rst │ next (h, v)                                        pins
///   ────┼───────────────────────────────────────────────────────────────────────────────
///    1  │ (0, 0) at once (asynchronous)                      shown for (0, 0)
///    0  │ the total successor of the module comment           functions of (h, v)
/// ```
pub fn vga_timing(
    b: &mut NetlistBuilder,
    cfg: &VgaTimingCfg,
    clk: Sig,
    rst: Sig,
) -> Option<VgaTimingOut> {
    let (hb, vb) = vga_check(b, cfg)?;
    let (h_total, v_total) = (cfg.h.total()?, cfg.v.total()?);

    // Each counter's clear flag is a function of the counters' own outputs, so the registers'
    // output wires are made first and driven afterwards (`hnl_bricks_mem::up_counter` allocates
    // its own `q` and so cannot take a flag that reads it).
    let h = b.wires("h", hb);
    let v = b.wires("v", vb);
    let h_last = at_least_const(b, &h, h_total - 1);
    let v_last = at_least_const(b, &v, v_total - 1);
    let frame_last = b.and(h_last, v_last);
    drive_counter(b, &h, h_last, None, clk, rst);
    drive_counter(b, &v, frame_last, Some(h_last), clk, rst);

    let h_in = within(
        b,
        &h,
        cfg.h.visible + cfg.h.front,
        cfg.h.visible + cfg.h.front + cfg.h.sync,
    );
    let v_in = within(
        b,
        &v,
        cfg.v.visible + cfg.v.front,
        cfg.v.visible + cfg.v.front + cfg.v.sync,
    );
    let hsync = if cfg.h_sync_high { h_in } else { b.not(h_in) };
    let vsync = if cfg.v_sync_high { v_in } else { b.not(v_in) };

    let h_past = at_least_const(b, &h, cfg.h.visible);
    let v_past = at_least_const(b, &v, cfg.v.visible);
    let h_vis = b.not(h_past);
    let v_vis = b.not(v_past);
    let active = b.and(h_vis, v_vis);

    Some(VgaTimingOut {
        h,
        v,
        hsync,
        vsync,
        active,
        line_end: h_last,
        frame_end: frame_last,
    })
}

/// A counter on the pre-allocated wires `q`: count up when `en` (always, when `None`), load 0
/// when `clear`, asynchronous reset to 0.  The cells of `hnl_bricks_mem::up_counter` with the
/// load value tied to 0, but with the register's output supplied by the caller.
fn drive_counter(b: &mut NetlistBuilder, q: &Bus, clear: Sig, en: Option<Sig>, clk: Sig, rst: Sig) {
    let one = b.konst(true);
    let en = en.unwrap_or(one);
    let zero = b.konst_bus(0, q.len());
    // The same cells `up_counter` builds: `q + en` through an incrementer, then a load mux.
    let (inc, _carry) = incrementer(b, q, en);
    let next = b.mux_bus(&inc, &zero, clear);
    b.dff_r_bus_into(&next, clk, rst, q);
}

/// Defines the module for `cfg` (once) and returns its name.  Ports `clk`, `rst`; outputs `h`,
/// `v`, `hsync`, `vsync`, `active`, `line_end`, `frame_end`.  An invalid `cfg` records a failure
/// on `b` and still returns the name.
pub fn vga_timing_module(b: &mut NetlistBuilder, cfg: &VgaTimingCfg) -> String {
    let name = module_name(cfg);
    b.define_once(&name, |b| {
        if vga_check(b, cfg).is_some() {
            let cfg = *cfg;
            b.define_module(&name, move |m| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                if let Some(o) = vga_timing(m, &cfg, clk, rst) {
                    m.output_bus("h", &o.h);
                    m.output_bus("v", &o.v);
                    m.output_sig("hsync", o.hsync);
                    m.output_sig("vsync", o.vsync);
                    m.output_sig("active", o.active);
                    m.output_sig("line_end", o.line_end);
                    m.output_sig("frame_end", o.frame_end);
                }
            });
        }
    });
    name
}

/// Instance form of [`vga_timing`].
pub fn vga_timing_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &VgaTimingCfg,
    clk: Sig,
    rst: Sig,
) -> Option<VgaTimingOut> {
    let m = vga_timing_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst) = (vec![clk], vec![rst]);
    let o = b.instance(inst, &m, &[("clk", &clk), ("rst", &rst)]);
    Some(VgaTimingOut {
        h: b.out_bus(&o, "h"),
        v: b.out_bus(&o, "v"),
        hsync: b.out_sig(&o, "hsync"),
        vsync: b.out_sig(&o, "vsync"),
        active: b.out_sig(&o, "active"),
        line_end: b.out_sig(&o, "line_end"),
        frame_end: b.out_sig(&o, "frame_end"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hardware_vm::hnl::HnlSimulator64;

    /// `at_least_const` and `within` against `>=` and `<` on every 3-bit input and every
    /// constant from 0 to 9 (so the constants 0, "does not fit" and "does not fit by far" are
    /// all met).
    #[test]
    fn the_constant_compares_are_exact_on_every_input() {
        for k in 0..=9usize {
            for (lo, hi) in [(k, k + 1), (k, 8), (1, k.max(1))] {
                let mut b = NetlistBuilder::new("top");
                let x = b.input("x", 3);
                let ge = at_least_const(&mut b, &x, k);
                let win = within(&mut b, &x, lo, hi);
                b.output_sig("ge", ge);
                b.output_sig("win", win);
                let nl = b.finish().expect("builds");
                let mut sim = HnlSimulator64::new(&nl).expect("simulator");
                for v in 0..8usize {
                    let lanes: Vec<u64> = (0..3)
                        .map(|i| u64::from((v >> i) & 1 == 1) * u64::MAX)
                        .collect();
                    sim.set_input_lanes("x", &lanes).unwrap();
                    assert_eq!(
                        sim.read_lane("ge", 0).unwrap(),
                        u64::from(v >= k),
                        "x={v} k={k}"
                    );
                    assert_eq!(
                        sim.read_lane("win", 0).unwrap(),
                        u64::from(v >= lo && v < hi),
                        "x={v} window [{lo}, {hi})"
                    );
                }
            }
        }
    }

    #[test]
    fn a_constant_above_the_word_is_never_reached() {
        // Wider than the machine word: the shift guard must not overflow.
        let mut b = NetlistBuilder::new("top");
        let x = b.input("x", 70);
        let _ = at_least_const(&mut b, &x, usize::MAX);
        let _ = at_least_const(&mut b, &x, 5);
        assert!(b.finish().is_ok());
    }
}
