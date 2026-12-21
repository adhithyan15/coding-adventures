//! # The reference trace, and the per-clock comparison with the netlist
//!
//! Building a [`Reference`] runs the **three software sides** of the lock-step over a
//! [`Batch`], once:
//!
//! ```text
//!   (a) closed form  C(x, y, f)      hand-written integers      ---+
//!   (b) ISA model    lane_step on the concrete domain            ---+-- must agree, clock by clock
//!   (d) plain interpreter  u8 arithmetic, a different style      ---+     ((b) with (d) on every
//!                                                                          field; (b) with (a) on
//!   result: a Row per clock = the expected value of all 229 flops          every clean pixel)
//!           and of the three pin words, for every scenario
//! ```
//!
//! and then [`Reference::check`] runs the **fourth side**, the netlist, against that trace:
//!
//! ```text
//!   clock 0     scramble all 229 flops (random, per simulator lane), assert rst_n:
//!               every flop must be 0, the sync pins high, uio_oe = 0x3F        <- reset check
//!   clock 0     load the scenarios' start states (not in a reset entry, which runs on from
//!               the released reset image: the start-up exception of spec 4.6 executes)
//!   clock n     compare ALL 229 flops and uo_out, uio_out, uio_oe  with Row n; then tick
//! ```
//!
//! Comparing the flops **and** the pins is the lesson of Ingot-4
//! (`lessons.d/a-lock-step-that-reads-only-flip-flop-state-never-sees-faults.md`): a fault in
//! the display mux, in an output inverter or in the `uio` wiring never reaches a flop, and a
//! flop that ignores `rst` looks healthy in a simulator that starts at zero.
//!
//! ## Why the trace is built once
//!
//! The expensive part of a mutation sweep is the *mutants*, not the models. A trace is plain
//! `u64` words (bit `i` = scenario `i`), so checking a mutant is one pass of the simulator
//! and a few hundred word compares per clock; the models run once per batch, not once per
//! mutant.
//!
//! ## Which clocks have a closed form
//!
//! A pixel is *clean* when the group that computed it ran its slot 0 on a clock the run
//! actually executed with a fetched byte: state index `n >= slot + 17` (the group starts
//! `slot + 16` clocks before it is displayed and the byte of slot 0 is only in `ir` from clock
//! 1 on). For a valid shader (spec 2.5) the colour of a clean pixel depends on `(x, y, f)`
//! alone, whatever the registers held, which is exactly what the closed form says. The start-up
//! exception of spec 4.6 (the first two groups after reset) falls out of the same rule.

use gate_netlist_format::Netlist;
use ingotg1_isa::reference::closed_form;
use ingotg1_isa::ShaderImage;
use ingotg1_netlist::{build_top, pin, TopGpu};

use crate::error::LockstepError;
use crate::mirror::{step_all, Field, Mirror};
use crate::report::{Divergence, Kind, Phase, Side};
use crate::rng::Rng;
use crate::scenario::{Batch, MAX_SCENARIOS};

/// The flip-flops of the chip, in the order the simulator lists them, with their meaning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    names: Vec<String>,
    fields: Vec<Field>,
}

impl Layout {
    /// The number of flops of `build_top(4, 8)`.
    pub const FLOPS: usize = 229;

    /// Interpret a list of flop names. Every name must parse, none may repeat, and there must be
    /// exactly [`Layout::FLOPS`] of them: anything else is not the chip this harness knows.
    pub fn new(names: &[&str]) -> Result<Layout, LockstepError> {
        let mut fields = Vec::with_capacity(names.len());
        for n in names {
            let f = Field::parse(n)
                .ok_or_else(|| LockstepError::Layout(format!("unknown flop name {n:?}")))?;
            if fields.contains(&f) {
                return Err(LockstepError::Layout(format!("{n:?} repeats {f:?}")));
            }
            fields.push(f);
        }
        if fields.len() != Layout::FLOPS {
            return Err(LockstepError::Layout(format!(
                "{} flops, {} expected",
                fields.len(),
                Layout::FLOPS
            )));
        }
        Ok(Layout {
            names: names.iter().map(|s| s.to_string()).collect(),
            fields,
        })
    }

    /// The layout of the healthy `build_top(4, 8)`.
    pub fn chip() -> Result<Layout, LockstepError> {
        let nl = build_top(4, 8).map_err(|e| LockstepError::Layout(format!("{e:?}")))?;
        let gpu = TopGpu::new(&nl, &[[0; 16]])?;
        Layout::new(&gpu.sim().flop_names())
    }

    /// The flop names, in simulator order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The meaning of each flop, in simulator order.
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }
}

/// The expected pin words of one clock: `[bit]` is a word with bit `i` = scenario `i`.
#[derive(Clone, Debug)]
struct Row {
    flops: Vec<u64>,
    uo: Vec<u64>,
    uio: Vec<u64>,
    oe: Vec<u64>,
    /// The mirror's beam per scenario (for the report).
    beams: Vec<crate::beam::Beam>,
}

fn pin_words(values: impl Iterator<Item = u8>, bits: usize) -> Vec<u64> {
    let values: Vec<u8> = values.collect();
    (0..bits)
        .map(|b| {
            values
                .iter()
                .enumerate()
                .fold(0u64, |w, (i, v)| w | (u64::from((v >> b) & 1) << i))
        })
        .collect()
}

/// The flop words of up to 64 mirrors, in layout order (bit `i` of a word = mirror `i`).
pub(crate) fn flop_words(mirrors: &[Mirror], layout: &Layout) -> Vec<u64> {
    layout
        .fields
        .iter()
        .map(|&f| {
            mirrors
                .iter()
                .enumerate()
                .fold(0u64, |w, (i, m)| w | (u64::from(m.bit(f)) << i))
        })
        .collect()
}

fn row_of(mirrors: &[Mirror], layout: &Layout) -> Row {
    Row {
        flops: flop_words(mirrors, layout),
        uo: pin_words(mirrors.iter().map(Mirror::uo_out), 8),
        uio: pin_words(mirrors.iter().map(Mirror::uio_out), 8),
        oe: pin_words(mirrors.iter().map(|_| Mirror::UIO_OE), 8),
        beams: mirrors.iter().map(|m| m.beam).collect(),
    }
}

/// The three pin ports and the expected words of a row, in report order.
fn pin_ports(row: &Row) -> [(&'static str, &Vec<u64>); 3] {
    [
        (pin::UO_OUT, &row.uo),
        (pin::UIO_OUT, &row.uio),
        (pin::UIO_OE, &row.oe),
    ]
}

/// The expected behaviour of a [`Batch`], from the models alone.
#[derive(Clone, Debug)]
pub struct Reference {
    batch: Batch,
    layout: Layout,
    roms: Vec<[u8; 16]>,
    rows: Vec<Row>,
    reset_row: Row,
    scramble: Vec<u64>,
    pixels: u64,
}

impl Reference {
    /// Build the reference of `batch` for the chip's layout (built from a healthy netlist).
    pub fn build(batch: Batch) -> Result<Reference, LockstepError> {
        Reference::build_for(batch, Layout::chip()?)
    }

    /// Build the reference of `batch` for a given layout (so a sweep builds it once).
    pub fn build_for(batch: Batch, layout: Layout) -> Result<Reference, LockstepError> {
        batch.validate()?;
        let n = batch.scenarios.len();
        let names: Vec<String> = batch.scenarios.iter().map(|s| s.name.clone()).collect();
        let roms: Vec<[u8; 16]> = batch
            .scenarios
            .iter()
            .map(|s| s.image.rom_image())
            .collect();
        let images: Vec<ShaderImage> = batch.scenarios.iter().map(|s| s.image).collect();
        let mut mirrors: Vec<Mirror> = batch.scenarios.iter().map(|s| s.start()).collect();
        let mut rows = vec![row_of(&mirrors, &layout)];
        let mut pixels = 0u64;
        for clock in 0..batch.clocks {
            // (a) against (b): the colour the display is about to register, on clean pixels.
            for (i, (m, s)) in mirrors.iter().zip(&batch.scenarios).enumerate() {
                let Some(g) = s.golden else { continue };
                if !m.beam.active() || clock < u64::from(m.beam.slot()) + 17 {
                    continue;
                }
                let want = closed_form(g, (m.beam.h >> 2) as u8, (m.beam.v >> 1) as u8, m.beam.f);
                let got = m.shown();
                pixels += 1;
                if want != got {
                    return Err(LockstepError::Diverged(Box::new(Divergence {
                        clock,
                        phase: Phase::Run,
                        kind: Kind::Colour,
                        scenario: i,
                        scenario_name: names[i].clone(),
                        lane: Some(m.beam.display_lane()),
                        field: "colour".into(),
                        expected: want.into(),
                        got: got.into(),
                        expected_side: Side::ClosedForm,
                        got_side: Side::Model,
                        beam: m.beam,
                        slot: m.beam.slot(),
                        also: 0,
                    })));
                }
            }
            // (b) against (d), and the step itself.
            let holds: Vec<bool> = batch.scenarios.iter().map(|s| s.hold.at(clock)).collect();
            step_all(&mut mirrors, &images, &holds, clock, &names)?;
            rows.push(row_of(&mirrors, &layout));
        }
        let zero: Vec<Mirror> = Vec::new();
        let mut reset_row = row_of(&zero, &layout);
        reset_row.uo = pin_words((0..n).map(|_| 0x88), 8);
        reset_row.flops = vec![0; layout.fields.len()];
        reset_row.uio = pin_words((0..n).map(|_| 0), 8);
        reset_row.oe = pin_words((0..n).map(|_| Mirror::UIO_OE), 8);
        reset_row.beams = vec![crate::beam::Beam::default(); n];
        if batch.from_reset() && (rows[0].flops != reset_row.flops || rows[0].uo != reset_row.uo) {
            return Err(LockstepError::Scenario(
                "a reset entry's first row is not the reset image".into(),
            ));
        }
        let mut rng = Rng::new(batch.seed);
        let mask = lane_mask(n);
        let scramble = (0..layout.fields.len())
            .map(|_| rng.next_u64() & mask)
            .collect();
        Ok(Reference {
            batch,
            layout,
            roms,
            rows,
            reset_row,
            scramble,
            pixels,
        })
    }

    /// The batch this reference was built from.
    pub fn batch(&self) -> &Batch {
        &self.batch
    }

    /// The flop layout the rows are in.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// How many displayed pixels were compared with the closed form while building the reference
    /// (clean pixels of golden scenarios; the model, interpreter and closed form agreed on all).
    pub fn closed_form_pixels(&self) -> u64 {
        self.pixels
    }

    /// Clocks the reference covers.
    pub fn clocks(&self) -> u64 {
        self.batch.clocks
    }

    /// The expected value of flop `field` on clock `n` as a lane word (bit `i` = scenario `i`).
    pub fn expected_word(&self, n: usize, field: Field) -> Option<u64> {
        let i = self.layout.fields.iter().position(|&f| f == field)?;
        self.rows.get(n).map(|r| r.flops[i])
    }

    /// Run the netlist `nl` (a healthy `build_top(4, 8)` or a mutated copy of its flattening)
    /// against the reference. `Ok(None)` means it agreed on every flop and pin on every clock,
    /// reset check included; `Ok(Some(d))` is the first divergence.
    pub fn check(&self, nl: &Netlist) -> Result<Option<Divergence>, LockstepError> {
        let roms = vec![[0u8; 16]; MAX_SCENARIOS];
        let mut gpu = TopGpu::new(nl, &roms)?;
        self.check_on(&mut gpu)
    }

    /// As [`Reference::check`], on a simulator that already exists (it must have been built with
    /// [`MAX_SCENARIOS`] ROM images; a sweep reuses one per mutant for all of its batches). The
    /// state it is left in does not matter: the check starts by scrambling and resetting.
    pub fn check_on(&self, gpu: &mut TopGpu) -> Result<Option<Divergence>, LockstepError> {
        let n = self.batch.scenarios.len();
        if gpu.lanes() != MAX_SCENARIOS {
            return Err(LockstepError::Sim(format!(
                "{} simulator lanes, {MAX_SCENARIOS} expected",
                gpu.lanes()
            )));
        }
        let names = gpu.sim().flop_names();
        if names.len() != self.layout.names.len()
            || names.iter().zip(&self.layout.names).any(|(a, b)| a != b)
        {
            return Err(LockstepError::Layout(
                "the simulator's flops are not the layout of the reference".into(),
            ));
        }
        for (lane, rom) in self.roms.iter().enumerate() {
            gpu.set_rom(lane, *rom)?;
        }
        gpu.set_hold(false)?;
        // Reset check: scramble every flop, then assert the asynchronous reset.
        gpu.release()?;
        gpu.sim_mut().load_state(&self.scramble)?;
        gpu.assert_reset()?;
        if let Some(d) = self.diff(gpu, &self.reset_row, 0, Phase::Reset)? {
            return Ok(Some(d));
        }
        gpu.release()?;
        // A batch entered by reset runs on from the released reset image (the start-up exception
        // of spec 4.6 is executed); every other batch loads its start state.
        if !self.batch.from_reset() {
            gpu.sim_mut().load_state(&self.rows[0].flops)?;
        }
        // Run.
        let mut last_hold = 0u64;
        for (clock, row) in (0u64..).zip(&self.rows) {
            if let Some(d) = self.diff(gpu, row, clock, Phase::Run)? {
                return Ok(Some(d));
            }
            if clock < self.batch.clocks {
                let hold = (0..n).fold(0u64, |w, i| {
                    w | (u64::from(self.batch.scenarios[i].hold.at(clock)) << i)
                });
                if hold != last_hold {
                    let mut words = vec![0u64; 8];
                    words[6] = hold;
                    gpu.sim_mut().set_input_lanes(pin::UIO_IN, &words)?;
                    last_hold = hold;
                }
                gpu.tick()?;
            }
        }
        Ok(None)
    }

    /// Compare the simulator with one row; build the report for the first difference.
    fn diff(
        &self,
        gpu: &TopGpu,
        row: &Row,
        clock: u64,
        phase: Phase,
    ) -> Result<Option<Divergence>, LockstepError> {
        let n = self.batch.scenarios.len();
        let mask = lane_mask(n);
        let state = gpu.sim().state();
        let state_diffs: Vec<(usize, u64)> = state
            .iter()
            .zip(&row.flops)
            .enumerate()
            .filter_map(|(i, (g, e))| {
                let x = (g ^ e) & mask;
                (x != 0).then_some((i, x))
            })
            .collect();
        let mut pin_diffs: Vec<(&'static str, usize, u64)> = Vec::new();
        for (port, want) in pin_ports(row) {
            let got = gpu.sim().read_lanes(port)?;
            for (bit, (g, e)) in got.iter().zip(want.iter()).enumerate() {
                let x = (g ^ e) & mask;
                if x != 0 {
                    pin_diffs.push((port, bit, x));
                }
            }
        }
        let lowest = state_diffs
            .iter()
            .map(|d| d.1)
            .chain(pin_diffs.iter().map(|d| d.2))
            .map(u64::trailing_zeros)
            .min();
        let Some(lane) = lowest else { return Ok(None) };
        let lane = lane as usize;
        let on_lane = |x: u64| (x >> lane) & 1 == 1;
        let sdiffs: Vec<usize> = state_diffs
            .iter()
            .filter(|d| on_lane(d.1))
            .map(|d| d.0)
            .collect();
        let pdiffs: Vec<(&'static str, usize)> = pin_diffs
            .iter()
            .filter(|d| on_lane(d.2))
            .map(|d| (d.0, d.1))
            .collect();
        let also = sdiffs.len() + pdiffs.len() - 1;
        let bit_of = |w: u64| (w >> lane) & 1;
        let (kind, field, gpu_lane, expected, got) = if let Some(&i) = sdiffs.first() {
            let (group, _) = self.layout.fields[i].group();
            // The whole register value around the bit that differs.
            let (mut e, mut g) = (0u64, 0u64);
            for (j, f) in self.layout.fields.iter().enumerate() {
                let (name, bit) = f.group();
                if name == group {
                    e |= bit_of(row.flops[j]) << bit;
                    g |= bit_of(state[j]) << bit;
                }
            }
            (Kind::State, group, self.layout.fields[i].gpu_lane(), e, g)
        } else {
            let port = pdiffs[0].0;
            let word = |ws: &[u64]| {
                ws.iter()
                    .enumerate()
                    .fold(0u64, |v, (b, w)| v | (bit_of(*w) << b))
            };
            let got = gpu.sim().read_lanes(port)?;
            let want = pin_ports(row)
                .into_iter()
                .find(|(p, _)| *p == port)
                .map(|(_, w)| w.clone())
                .unwrap_or_default();
            (Kind::Pin, port.to_string(), None, word(&want), word(&got))
        };
        Ok(Some(Divergence {
            clock,
            phase,
            kind,
            scenario: lane,
            scenario_name: self.batch.scenarios[lane].name.clone(),
            lane: gpu_lane,
            field,
            expected,
            got,
            expected_side: Side::Model,
            got_side: Side::Netlist,
            beam: row.beams[lane],
            slot: row.beams[lane].slot(),
            also,
        }))
    }
}

fn lane_mask(n: usize) -> u64 {
    if n >= 64 {
        u64::MAX
    } else {
        (1u64 << n) - 1
    }
}
