//! # `build_top`: the whole Ingot-G1 chip, and `TopGpu`, its simulation harness (slice G1-06)
//!
//! This is the assembly of spec sections 3 to 5. Every block was built and tested on its own in
//! the earlier slices; this file only **wires** them, in the Tiny Tapeout pin profile of
//! section 5:
//!
//! ```text
//!                 clk rst_n ena           ui_in[7:0] = rom_data              uio_in[6] = hold
//!                   |    |                     |                                  |
//!                   |  NOT --> rst            |                                  |
//!   +---------------v----v--------------------v----------------------------------v-------+
//!   | u_vga  (vga-timing brick, canonical h' v' hsync vsync active)                      |
//!   |    | h v                                                                           |
//!   |    v                                                                               |
//!   | u_lead (ig1_lead): nstart start dload  x0..x3  y  f  grp frm                        |
//!   |    |                                                                               |
//!   | u_front (ig1_front): ir <-- rom_data;  done;  decoder lines (gated by go)           |
//!   |    |                                                                               |
//!   | u_lane0 .. u_lane3 (ig1_lane): regs, ALU, RDS mux, mask, colour c --> display d     |
//!   |    | d0 d1 d2 d3                                                                   |
//!   | display: d[h'[3:2]] AND active --> 6 colour flops;  hs, vs flops                   |
//!   +----|-----------------------------------------------------------------------------+
//!        v
//!   uo_out = { hsync_n, B0, G0, R0, vsync_n, B1, G1, R1 }       uio_out = { 0 0 frm grp rom_addr[3:0] }
//! ```
//!
//! ## Pin map (spec section 5), as built
//!
//! | pin | dir | meaning |
//! |---|---|---|
//! | `ui_in[7:0]` | in | `rom_data`: the shader byte for `rom_addr` (registered into `ir`) |
//! | `uo_out[0]`, `[4]` | out | `R1 = c[5]`, `R0 = c[4]` |
//! | `uo_out[1]`, `[5]` | out | `G1 = c[3]`, `G0 = c[2]` |
//! | `uo_out[2]`, `[6]` | out | `B1 = c[1]`, `B0 = c[0]` |
//! | `uo_out[3]` | out | `vsync_n` |
//! | `uo_out[7]` | out | `hsync_n` |
//! | `uio_out[3:0]` | out | `rom_addr = h'[3:0]` (rotated ROM image) |
//! | `uio_out[4]` | out | `grp`: registered, high during slot 0 |
//! | `uio_out[5]` | out | `frm`: registered, one clock per frame |
//! | `uio_out[7:6]` | out | 0 |
//! | `uio_in[6]` | in | `hold` (two-flop synchroniser inside) |
//! | `uio_in[7:0]` otherwise, `ena` | in | unused |
//! | `uio_oe` | out | constant `0011_1111` |
//! | `clk`, `rst_n` | in | pixel clock; active-low reset (inverted once, inside) |
//!
//! ## Reset
//!
//! All 229 flops (at 4 x 8) are `DFF_R`, reset asynchronously to 0. The sync flops store the
//! pulse **active-high** and the pins are `hsync_n = NOT hs`, `vsync_n = NOT vs`, so the reset
//! image puts both sync pins **high** (inactive) and the colour pins at 0, even before the first
//! clock (spec 3.5 and 4.5).
//!
//! ## `W` below six
//!
//! The colour is `min(6, W)` bits wide (the 4-bit RGBI colour of the spec's G0 instance at
//! `W = 4`). It is zero-extended at the *top* to the six colour pins: the colour register's
//! bits keep their pins (`c[0]` is `B0`, `c[3]` is `G1`) and the missing high bits (`c[5:4]`,
//! the red pair, at `W = 4`) are 0 (see the README, Decisions).

use gate_netlist_format::Netlist;
use hardware_vm::hnl::{HnlError, HnlSimulator64};
use hnl_bricks_comb::mux_tree;
use hnl_bricks_io::{vga_timing_inst, VgaTimingCfg};
use hnl_builder::{BuildError, Bus, NetlistBuilder};

use crate::decoder::DECODER_SINGLE_PORTS;
use crate::front::front_module;
use crate::lane::{lane_module, LaneCfg, COLOUR_BITS};
use crate::lead::{lead_module, LeadCfg};

/// Clocks per shader group (the budget of spec section 4.2).
pub const SLOTS: usize = 16;

/// The pin names of the top module, for the harness and the tests.
pub mod pin {
    /// `ui_in`: the ROM data byte.
    pub const UI_IN: &str = "ui_in";
    /// `uo_out`: the VGA pins.
    pub const UO_OUT: &str = "uo_out";
    /// `uio_in`: only bit 6, `hold`, is read.
    pub const UIO_IN: &str = "uio_in";
    /// `uio_out`: `rom_addr`, `grp`, `frm`.
    pub const UIO_OUT: &str = "uio_out";
    /// `uio_oe`: the constant `0x3F`.
    pub const UIO_OE: &str = "uio_oe";
    /// The pixel clock.
    pub const CLK: &str = "clk";
    /// The active-low reset.
    pub const RST_N: &str = "rst_n";
    /// Tiny Tapeout's enable, unused.
    pub const ENA: &str = "ena";
}

/// `uo_out` bit of each pin, in the order `[R1, G1, B1, vsync_n, R0, G0, B0, hsync_n]`.
pub const UO_BITS: [&str; 8] = ["R1", "G1", "B1", "vsync_n", "R0", "G0", "B0", "hsync_n"];

/// The colour bit (index into `RRGGBB`, `c[5]` = R1) that drives each `uo_out` bit, or `None`
/// for the two sync bits.
pub const UO_COLOUR_BIT: [Option<usize>; 8] = [
    Some(5),
    Some(3),
    Some(1),
    None,
    Some(4),
    Some(2),
    Some(0),
    None,
];

/// Build the whole chip with `lanes` GPU lanes (2 or 4) of `w` bits (even, 4..=8).
///
/// The top module is named `tt_um_ingot_g1` and has the Tiny Tapeout ports of [`pin`]. An
/// invalid shape is the builder's error, never a panic.
pub fn build_top(lanes: usize, w: usize) -> Result<Netlist, BuildError> {
    let mut b = NetlistBuilder::new("tt_um_ingot_g1");
    let lane_cfg = LaneCfg { lanes, width: w };
    let lead_cfg = LeadCfg { lanes, width: w };
    let ui_in = b.input(pin::UI_IN, 8);
    let uio_in = b.input(pin::UIO_IN, 8);
    let clk = b.input_bit(pin::CLK);
    let rst_n = b.input_bit(pin::RST_N);
    let _ena = b.input_bit(pin::ENA);
    // Both shapes must be valid (the lead glue limits `W` to 4..=8) and the cell budget fits.
    let ok =
        lane_cfg.validate(&mut b) && lead_cfg.validate(&mut b) && b.budget(Some(400 * lanes + 900));
    if !ok {
        return b.finish();
    }
    let rst = b.not(rst_n);

    // ---- the timing brick, through its generic interface
    let Some(vga) = vga_timing_inst(&mut b, "u_vga", &VgaTimingCfg::vga_640x480(), clk, rst) else {
        return b.finish();
    };

    // ---- the lead glue
    let lead_name = lead_module(&mut b, &lead_cfg);
    let hold = uio_in.get(6).copied().unwrap_or_else(|| b.placeholder());
    let lead = b.instance(
        "u_lead",
        &lead_name,
        &[
            ("h", &vga.h),
            ("v", &vga.v),
            ("hold", &vec![hold]),
            ("clk", &vec![clk]),
            ("rst", &vec![rst]),
        ],
    );
    let start = b.out_sig(&lead, "start");
    let nstart = b.out_sig(&lead, "nstart");
    let dload = b.out_sig(&lead, "dload");
    let grp = b.out_sig(&lead, "grp");
    let frm = b.out_sig(&lead, "frm");
    let y = b.out_bus(&lead, "y");
    let f = b.out_bus(&lead, "f");

    // ---- the shared front end: ir, done, decoder
    let front_name = front_module(&mut b);
    let fr = b.instance(
        "u_front",
        &front_name,
        &[
            ("rom_data", &ui_in),
            ("start", &vec![start]),
            ("clk", &vec![clk]),
            ("rst", &vec![rst]),
        ],
    );
    let ir = b.out_bus(&fr, "ir");
    let go = b.out_sig(&fr, "go");
    let rd = b.out_bus(&fr, "rd");
    let lines: Vec<_> = DECODER_SINGLE_PORTS
        .iter()
        .map(|p| (*p, b.out_sig(&fr, p)))
        .collect();
    let line = |name: &str| {
        lines
            .iter()
            .find(|(p, _)| *p == name)
            .map(|&(_, s)| vec![s])
            .unwrap_or_default()
    };

    // ---- the lanes
    let lane_name = lane_module(&mut b, &lane_cfg);
    let mut d_buses: Vec<Bus> = Vec::new();
    for k in 0..lanes {
        let x = b.out_bus(&lead, &format!("x{k}"));
        let lane_id = b.konst_bus(k as u64, w);
        let o = b.instance(
            &format!("u_lane{k}"),
            &lane_name,
            &[
                ("ir", &ir),
                ("rd", &rd),
                ("h_unary", &line("h_unary")),
                ("h_ldi", &line("h_ldi")),
                ("h_rds", &line("h_rds")),
                ("we", &line("we")),
                ("out", &line("out")),
                ("cmp", &line("cmp")),
                ("mset", &line("mset")),
                ("mnot", &line("mnot")),
                ("nstart", &vec![nstart]),
                ("go", &vec![go]),
                ("dload", &vec![dload]),
                ("x", &x),
                ("y", &y),
                ("f", &f),
                ("lane_id", &lane_id),
                ("clk", &vec![clk]),
                ("rst", &vec![rst]),
            ],
        );
        d_buses.push(b.out_bus(&o, "d"));
    }

    // ---- the display: d[h'[3:2]] (or d[h'[3]] with two lanes) gated by `active`
    let lane_bits = lead_cfg.lane_bits();
    let sel: Bus = vga.h[4 - lane_bits..4].to_vec();
    let shown = mux_tree(&mut b, &d_buses, &sel);
    let zero = b.konst(false);
    let colour: Vec<_> = (0..COLOUR_BITS)
        .map(|i| {
            let src = shown.get(i).copied().unwrap_or(zero);
            b.and(src, vga.active)
        })
        .collect();

    // ---- the output registers: six colour bits, hs and vs stored active-high
    let colour_q: Vec<_> = colour.iter().map(|&c| b.dff_r(c, clk, rst)).collect();
    let hs_in = b.not(vga.hsync);
    let vs_in = b.not(vga.vsync);
    let hs = b.dff_r(hs_in, clk, rst);
    let vs = b.dff_r(vs_in, clk, rst);
    let hsync_n = b.not(hs);
    let vsync_n = b.not(vs);
    let uo: Bus = UO_COLOUR_BIT
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            Some(bit) => colour_q[*bit],
            None if i == 3 => vsync_n,
            None => hsync_n,
        })
        .collect();
    b.output_bus(pin::UO_OUT, &uo);

    // ---- uio: rom_addr, grp, frm, and the direction mask
    let mut uio: Bus = vga.h[..4].to_vec();
    uio.push(grp);
    uio.push(frm);
    uio.push(zero);
    uio.push(zero);
    b.output_bus(pin::UIO_OUT, &uio);
    let oe = b.konst_bus(0x3F, 8);
    b.output_bus(pin::UIO_OE, &oe);

    b.finish()
}

/// The simulation harness: the chip, up to 64 external ROMs (one per simulator lane) and the
/// pins.
///
/// "Lanes" here are the simulator's 64 bit-parallel copies of the design, **not** the GPU's
/// lanes (spec section 9). Simulator lane `l` has its own 16-byte ROM image `roms[l]`; all
/// other inputs are common.
///
/// ```text
///   tick():   read uio_out[3:0] (rom_addr) of every sim lane --> ui_in = rom[addr]  (the ROM
///             answers combinationally, well inside the clock period) --> one rising edge
/// ```
///
/// The ROM image is the *rotated* image of the spec (`rom[a]` = slot `(a + 1) mod 16`), as
/// [`ingotg1_isa::ShaderImage::rom_image`] gives it.
pub struct TopGpu {
    sim: HnlSimulator64,
    roms: Vec<[u8; SLOTS]>,
    cycles: u64,
}

fn lanes_of(f: &dyn Fn(usize) -> u64, n: usize, width: u32) -> Vec<u64> {
    (0..width)
        .map(|bit| (0..n).fold(0u64, |acc, l| acc | (((f(l) >> bit) & 1) << l)))
        .collect()
}

impl TopGpu {
    /// A harness for `netlist` with one ROM image per simulator lane (1..=64 of them). The chip
    /// is left **in reset** (`rst_n = 0`, `hold = 0`); call [`TopGpu::release`] to start.
    pub fn new(netlist: &Netlist, roms: &[[u8; SLOTS]]) -> Result<TopGpu, HnlError> {
        if roms.is_empty() || roms.len() > 64 {
            return Err(HnlError::BadLane(format!(
                "{} ROM images (1..=64 expected)",
                roms.len()
            )));
        }
        let mut sim = HnlSimulator64::new(netlist)?;
        sim.set_input(pin::RST_N, 0)?;
        sim.set_input(pin::UIO_IN, 0)?;
        sim.set_input(pin::ENA, 1)?;
        let mut t = TopGpu {
            sim,
            roms: roms.to_vec(),
            cycles: 0,
        };
        t.present_rom()?;
        Ok(t)
    }

    /// Number of simulator lanes (ROM images).
    pub fn lanes(&self) -> usize {
        self.roms.len()
    }

    /// Clock edges since [`TopGpu::release`] (or since the last [`TopGpu::seek`]).
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// The underlying simulator (flop names, state).
    pub fn sim(&self) -> &HnlSimulator64 {
        &self.sim
    }

    /// Mutable access to the underlying simulator.
    pub fn sim_mut(&mut self) -> &mut HnlSimulator64 {
        &mut self.sim
    }

    /// Drive the ROM data pins for the address every simulator lane is presenting now.
    fn present_rom(&mut self) -> Result<(), HnlError> {
        let n = self.roms.len();
        let addr: Vec<u64> = (0..n)
            .map(|l| self.sim.read_lane(pin::UIO_OUT, l).map(|v| v & 0xF))
            .collect::<Result<_, _>>()?;
        let byte = |l: usize| u64::from(self.roms[l][addr[l] as usize]);
        let lanes = lanes_of(&byte, n, 8);
        self.sim.set_input_lanes(pin::UI_IN, &lanes)
    }

    /// Replace the external ROM of simulator lane `lane` (a rotated image, as
    /// [`ingotg1_isa::ShaderImage::rom_image`] gives it) while the chip runs. The new bytes are
    /// on the data pins from the next presented address, so the switch point is whatever clock the
    /// caller picks (see the README, "Switching the shader").
    pub fn set_rom(&mut self, lane: usize, rom: [u8; SLOTS]) -> Result<(), HnlError> {
        let slot = self
            .roms
            .get_mut(lane)
            .ok_or_else(|| HnlError::BadLane(format!("no simulator lane {lane}")))?;
        *slot = rom;
        self.present_rom()
    }

    /// Drive `rst_n` high: the chip starts at `h' = v' = 0`.
    pub fn release(&mut self) -> Result<(), HnlError> {
        self.sim.set_input(pin::RST_N, 1)?;
        self.cycles = 0;
        self.present_rom()
    }

    /// Drive `rst_n` low (an asynchronous reset: the state is cleared at once).
    pub fn assert_reset(&mut self) -> Result<(), HnlError> {
        self.sim.set_input(pin::RST_N, 0)?;
        self.cycles = 0;
        self.present_rom()
    }

    /// Drive the `hold` pin (`uio_in[6]`) the same in every simulator lane.
    pub fn set_hold(&mut self, hold: bool) -> Result<(), HnlError> {
        self.sim.set_input(pin::UIO_IN, u64::from(hold) << 6)
    }

    /// One full clock: the ROM answers the current address, then a rising edge.
    pub fn tick(&mut self) -> Result<(), HnlError> {
        self.present_rom()?;
        self.sim.tick(pin::CLK)?;
        self.cycles += 1;
        self.present_rom()
    }

    /// `n` clocks.
    pub fn run(&mut self, n: u64) -> Result<(), HnlError> {
        for _ in 0..n {
            self.tick()?;
        }
        Ok(())
    }

    /// The pin word `name` (`uo_out`, `uio_out`, `uio_oe`) of simulator lane `lane`.
    pub fn pins(&self, name: &str, lane: usize) -> Result<u64, HnlError> {
        self.sim.read_lane(name, lane)
    }

    /// `uo_out` of lane `lane`.
    pub fn uo(&self, lane: usize) -> Result<u64, HnlError> {
        self.pins(pin::UO_OUT, lane)
    }

    /// The six colour bits `RRGGBB` shown on the pins of lane `lane`.
    pub fn colour(&self, lane: usize) -> Result<u8, HnlError> {
        let uo = self.uo(lane)?;
        let mut c = 0u8;
        for (i, bit) in UO_COLOUR_BIT.iter().enumerate() {
            if let Some(bit) = bit {
                c |= (((uo >> i) & 1) as u8) << bit;
            }
        }
        Ok(c)
    }

    /// `(hsync_n, vsync_n)` of lane `lane`.
    pub fn syncs(&self, lane: usize) -> Result<(bool, bool), HnlError> {
        let uo = self.uo(lane)?;
        Ok(((uo >> 7) & 1 == 1, (uo >> 3) & 1 == 1))
    }

    /// Jump the counters to the canonical position `(h, v)` with frame counter `f`, as a test
    /// shortcut to reach a late line without simulating the lines before it.
    ///
    /// This **writes flip-flops directly**, which no chip input can do. It sets the timing
    /// brick's `h` and `v` and the glue's `f`; every other flop keeps its value, which is why
    /// the caller should seek to the *pre-roll* of the line it wants (a position a few groups
    /// before `h' = 784`): the shader state is dirty (registers are not cleared per group, spec
    /// 2.5), but a valid shader never reads it, and the group before the one that matters has
    /// recomputed everything by the time the beam gets there.
    ///
    /// `h` must be below 800, `v` below 525 and `f` below `2^W` (the width of the frame
    /// counter); anything else is an `HnlError::BadLane` and nothing is written.
    pub fn seek(&mut self, h: u64, v: u64, f: u64) -> Result<(), HnlError> {
        let names: Vec<String> = self
            .sim
            .flop_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        let f_bits = self.f_width(&names);
        if h >= 800 || v >= 525 || (f_bits < 64 && f >> f_bits != 0) {
            return Err(HnlError::BadLane(format!(
                "seek({h}, {v}, {f}): h < 800, v < 525 and f < 2^{f_bits} expected"
            )));
        }
        // (instance, net, value, how many bits it must have)
        let fields: [(&str, &str, u64, usize); 3] = [
            ("u_vga", "h", h, 10),
            ("u_vga", "v", v, 10),
            ("u_lead", "f", f, f_bits),
        ];
        let mut writes: Vec<(&str, u64)> = Vec::new();
        for (inst, net, value, bits) in fields {
            let mut found = 0;
            for name in &names {
                if let Some(bit) = indexed(name, inst, net) {
                    let word = if (value >> bit) & 1 == 1 { u64::MAX } else { 0 };
                    writes.push((name.as_str(), word));
                    found += 1;
                }
            }
            if found != bits || bits == 0 {
                return Err(HnlError::UnknownSignal(format!(
                    "seek: {found} flops for {inst}.{net}, expected {bits}"
                )));
            }
        }
        self.sim.load_state_named(&writes)?;
        self.cycles = 0;
        self.present_rom()
    }

    /// The width of the `f` counter: the flops named `u_lead_u_f_<n>`.
    fn f_width(&self, names: &[String]) -> usize {
        names
            .iter()
            .filter(|n| indexed(n, "u_lead", "f").is_some())
            .count()
    }
}

/// If flop `name` is the flop the builder named for bit `n` of the bus `net` inside instance
/// `inst` (`{inst}_u_{net}_{n}`), return `n`. The builder numbers a bus's wires from 0 in bit
/// order the first time a hint is used in a module; `tests/test_top.rs` checks that the seek
/// really lands on the counters.
fn indexed(name: &str, inst: &str, net: &str) -> Option<u32> {
    name.strip_prefix(&format!("{inst}_u_{net}_"))?.parse().ok()
}
