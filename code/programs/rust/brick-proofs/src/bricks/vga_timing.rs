//! # The time-dependent brick: `vga-timing` (ING05 4.5 and the 2.10 pattern)
//!
//! `vga-timing` makes the pulses a monitor needs: two counters, `h` along a line and `v` down a
//! frame, and five pins that are windows on them.  It is about a *sequence of clocks*: one
//! frame is 420 000 of them, far past what a bounded model check (`bmc`, at most 32 clocks)
//! can speak for.  So, as ING05 2.10 says, the claim is made in **three parts** and the report
//! shows the weakest:
//!
//! ```text
//!   part 1  the netlist equals a small spec machine from EVERY state          receipt rows
//!             twins (5 x 5, 6 x 3, 8 x 5): enumerated over all states and inputs exhaustive
//!             real 800 x 525: SAT miter with the DRAT check, and the
//!               invariant h < 800, v < 525 the step claim is stated under     checked
//!   part 2  the spec machine ALONE makes the right frame                       run here, in `pattern`
//!             sync run lengths, porches and 800 x 525 totals, against a closed
//!             form with no counter, over the 11 664-set grid (totals up to 9)
//!             and the registered sets; and every state heals within a line     exhaustive over that domain
//!   part 3  the netlist, simulated from reset at the pins for two whole frames,
//!           shows what the closed form says on every clock                     tested
//! ```
//!
//! Parts 2 and 3 are not receipt rows (ING05 2.10: v1 has no "simulated N clocks from reset"
//! row kind, and nothing calls such a run `bounded(N)`); they run every time `conform` does and
//! are reported there.  The weakest of the three is `tested`.
//!
//! ## The rows of each parameter set
//!
//! ```text
//!   <P>/reset             from any state, one reset clock reaches (0, 0)                     (reset)
//!   <P>/inv/base, /step   h < h_total and v < v_total is inductive from reset                (invariant)
//!   <P>/step/miter        the netlist equals the spec machine under that invariant           (step-equiv, SAT)
//!   <P>/step/exhaustive   the same, enumerated over every state the invariant allows         (enumerated)
//!   <P>/miter             the netlist equals the spec machine from EVERY state: no invariant (SAT, DRAT)
//!   <P>/exhaustive        the same, enumerated over every input and state                    (enumerated)
//! ```
//!
//! The last two are the **totality** claim: the brick has no state, reachable or not, where it
//! disagrees with the spec machine, and the spec machine gives every state a successor (a counter
//! at or above its total wraps to 0 at the next line end).  The twins have registers that hold
//! values above their totals, so they enumerate exactly the states a power-of-two brick has none of.
//!
//! ## Parameters
//!
//! `h_visible, h_front, h_sync, h_back`, the same for `v_`, and the two polarities `h_pos` and
//! `v_pos` (`1` = the pulse is a 1).  Four sets are registered:
//!
//! | set | role | line x frame | note |
//! |---|---|---|---|
//! | 640/16/96/48 and 480/10/2/33, both pulses negative | real | 800 x 525 | the VGA default |
//! | 1/0/2/2 and 2/0/2/1, `v_pos` | twin | 5 x 5 | totals that are not powers of two |
//! | 2/0/2/2 and 1/0/2/0, `h_pos` | twin | 6 x 3 | the same, with different counter widths |
//! | 3/1/4/0 and 2/1/1/1, `v_pos` | twin | 8 x 5 | a power-of-two line with no back porch: the sync window ends at 2^3, the terminal count is all ones, and the vertical invariant still says something |
//!
//! A set whose **two** totals are both powers of two cannot be registered while the invariant is
//! per brick: `h < h_total and v < v_total` is then true of every state, no mutation of the netlist
//! can break it, and HW06 finds no engine control for its rows.  Every registered set therefore
//! has at least one total that is not a power of two.
//!
//! **Why the twins are not `8 x 4`** (ING05 4.5 said "the twin with totals 8 x 4"; the spec text
//! is updated to say what is built).  The invariant `h < h_total and v < v_total` is registered
//! for the whole brick, so every set carries its rows, and every invariant row must come with an
//! engine control: a mutation of the netlist that makes the obligation fail (HW06).  For totals
//! `8 x 4` the counters are exactly 3 and 2 bits wide, so the invariant is a tautology and no
//! mutation can break it; the control cannot be made.  Totals that are not powers of two make the
//! invariant say something, and they are the better twin anyway: their registers hold values the
//! counters never reach from reset, so the all-states enumeration exercises the **totality** of
//! the next state, which `8 x 4` cannot.
//!
//! The twins' porches differ and every horizontal sync pulse is at least two clocks long on
//! purpose: a "swap the porches" or "make the pulse one clock wide" sabotage must change
//! something in every registered set, or it would not be rejected there.

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, PatternPart, Role, Rung, SetInfo};
use brick_models::models::vga_timing::{
    check_sequence, frame_pins, machine_next, native, Axis, Fault, Params, Pins, VgaInRange,
    VgaModel, VgaRst, FILES,
};
use hnl_bricks_io::{vga_timing_module, VgaAxis, VgaTimingCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, Machine};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "vga-timing";

/// The invariant's name: its rows are `<P>/inv/base` and `<P>/inv/step`.
const INVARIANT: &str = "inv";

const fn axis(visible: u64, front: u64, sync: u64, back: u64) -> Axis {
    Axis {
        visible,
        front,
        sync,
        back,
    }
}

/// The registered sets: the real 640x480 at 60 Hz, the 6 x 3 twin, the 5 x 5 twin, and the 8 x 5
/// twin whose line is a power of two.
const SETS: [(Params, Role); 4] = [
    (
        Params {
            h: axis(640, 16, 96, 48),
            v: axis(480, 10, 2, 33),
            h_pos: false,
            v_pos: false,
        },
        Role::Real,
    ),
    (
        Params {
            h: axis(2, 0, 2, 2),
            v: axis(1, 0, 2, 0),
            h_pos: true,
            v_pos: false,
        },
        Role::Twin,
    ),
    (
        Params {
            h: axis(1, 0, 2, 2),
            v: axis(2, 0, 2, 1),
            h_pos: false,
            v_pos: true,
        },
        Role::Twin,
    ),
    (
        Params {
            h: axis(3, 1, 4, 0),
            v: axis(2, 1, 1, 1),
            h_pos: false,
            v_pos: true,
        },
        Role::Twin,
    ),
];

/// The canonical params string of `p`: ten keys, sorted by `brick-kit`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("h_back", p.h.back)
        .int("h_front", p.h.front)
        .flag("h_pos", p.h_pos)
        .int("h_sync", p.h.sync)
        .int("h_visible", p.h.visible)
        .int("v_back", p.v.back)
        .int("v_front", p.v.front)
        .flag("v_pos", p.v_pos)
        .int("v_sync", p.v.sync)
        .int("v_visible", p.v.visible)
        .canonical()
        .unwrap_or_default()
}

/// The parameters a canonical string names, or why it is refused.  The string must be exactly
/// what [`params_of`] writes: a missing or extra key, a leading zero, a value outside the
/// supported range or a polarity other than 0 and 1 is refused, not tolerated.
fn parse(params: &str) -> Result<Params, String> {
    const KEYS: [&str; 10] = [
        "h_back",
        "h_front",
        "h_pos",
        "h_sync",
        "h_visible",
        "v_back",
        "v_front",
        "v_pos",
        "v_sync",
        "v_visible",
    ];
    let pairs: Vec<&str> = params.split(';').collect();
    if pairs.len() != KEYS.len() {
        return Err("the params are the ten keys h_back .. v_visible".to_string());
    }
    let mut values = [0u64; 10];
    for (i, pair) in pairs.iter().enumerate() {
        let (key, text) = pair
            .split_once('=')
            .ok_or_else(|| "each pair is key=value".to_string())?;
        if key != KEYS[i] {
            return Err(format!("expected the key {}", KEYS[i]));
        }
        values[i] = text
            .parse()
            .map_err(|_| "a value is a plain decimal number".to_string())?;
    }
    if values[2] > 1 || values[7] > 1 {
        return Err("a polarity is 0 or 1".to_string());
    }
    let p = Params {
        h: axis(values[4], values[1], values[3], values[0]),
        v: axis(values[9], values[6], values[8], values[5]),
        h_pos: values[2] == 1,
        v_pos: values[7] == 1,
    };
    p.check()?;
    if params_of(&p) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok(p)
}

/// The builder's configuration of `p`.  `p` has passed `Params::check`, so the lengths fit.
fn cfg_of(p: &Params) -> VgaTimingCfg {
    let to = |a: &Axis| VgaAxis {
        visible: a.visible as usize,
        front: a.front as usize,
        sync: a.sync as usize,
        back: a.back as usize,
    };
    VgaTimingCfg {
        h: to(&p.h),
        v: to(&p.v),
        h_sync_high: p.h_pos,
        v_sync_high: p.v_pos,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = vga_timing_module(&mut b, &cfg_of(p));
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name.clone();
    let flat = from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))?;
    Ok((flat, name))
}

/// The model sabotages, in the order of ING05 4.5.
const FAULTS: [(&str, Fault); 6] = [
    ("sync-one-clock", Fault::SyncOneClock),
    ("porches-swapped", Fault::PorchesSwapped),
    ("active-off-by-one", Fault::ActiveOffByOne),
    ("line-end-early", Fault::LineEndEarly),
    ("next-state-not-total", Fault::DeadCorner),
    ("out-of-range-no-wrap", Fault::OutOfRangeNoWrap),
];

impl BrickProof for Brick {
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn kind(&self) -> BrickKind {
        BrickKind::Seq
    }

    fn invariants(&self) -> Vec<String> {
        vec![INVARIANT.to_string()]
    }

    fn sets(&self) -> Vec<SetInfo> {
        SETS.iter()
            .map(|(p, role)| SetInfo {
                params: params_of(p),
                module: module_as_top(p).map(|(_, name)| name).unwrap_or_default(),
                role: *role,
                obligations: [
                    "reset",
                    "inv/base",
                    "inv/step",
                    "step/miter",
                    "step/exhaustive",
                    "miter",
                    "exhaustive",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        module_as_top(&parse(params)?).map(|(net, _)| net)
    }

    fn hostile(&self) -> Vec<String> {
        let ok = params_of(&SETS[1].0);
        let mut bad: Vec<String> = [
            "",
            "h_back=48",
            "x=1",
            "width=4",
            // a leading zero is not canonical
            "h_back=02;h_front=1;h_pos=1;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            // an extra key, an unsorted pair, a bad polarity
            "h_back=2;h_front=1;h_pos=1;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1;z=1",
            "h_front=1;h_back=2;h_pos=1;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            "h_back=2;h_front=1;h_pos=2;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            // nothing visible, no sync pulse, a frame too long, a number too long for a u64
            "h_back=2;h_front=1;h_pos=1;h_sync=2;h_visible=0;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            "h_back=2;h_front=1;h_pos=1;h_sync=0;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            "h_back=2;h_front=1;h_pos=1;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=4096",
            "h_back=18446744073709551616;h_front=1;h_pos=1;h_sync=2;h_visible=3;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
            "h_back=18446744073709551615;h_front=18446744073709551615;h_pos=1;h_sync=1;h_visible=1;v_back=1;v_front=0;v_pos=0;v_sync=2;v_visible=1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        bad.push(format!("{ok};"));
        bad
    }

    fn model_files(&self) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect()
    }

    fn time_dependent(&self) -> bool {
        true
    }
    /// The brick has a size parameter (a width, a depth, a table shape): row 6 asks for a twin.
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }

    /// The miter is expected to be real evidence: no collapse is declared.
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }

    fn sabotages(&self) -> Vec<String> {
        FAULTS.iter().map(|(name, _)| name.to_string()).collect()
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(i) => match FAULTS.get(i) {
                Some((_, f)) => *f,
                None => return Err(refusal("no such model sabotage")),
            },
        };
        let sets = self.sets();
        let params: Vec<Params> = sets
            .iter()
            .map(|s| parse(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<VgaModel> = params.iter().map(|p| VgaModel::wrong(*p, fault)).collect();
        let ranges: Vec<VgaInRange> = params.iter().map(|p| VgaInRange { p: *p }).collect();
        let rst = VgaRst;
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (k, s) in sets.iter().enumerate() {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let brick = || tag(self, &s.params).map_err(|e| refusal(e.to_string()));
            let (reset_id, inv_id) = (format!("{id}/reset"), format!("{id}/{INVARIANT}"));
            // The functional claims: the netlist equals the spec machine.
            //  * under the invariant `h < h_total, v < v_total` (the reachable states), and
            //  * from every state at all (the totality claim), by SAT and by enumeration.
            let step = Claim::step(&format!("{id}/step"), "", &models[k])
                .with_inv(&inv_id, &reset_id, &ranges[k])
                .with_rst(&rst)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            let every_state = Claim::step(&id, "", &models[k])
                .with_native(native(params[k]))
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            // The sixth sabotage is wrong only at a state the invariant excludes, so the step claim
            // under the invariant rightly accepts it; only the every-state claim is put to the
            // engine for it (the test of this brick shows the accepting half separately).
            if fault != Fault::OutOfRangeNoWrap {
                jobs.push(Job {
                    claim: step,
                    net: &nets[k],
                });
            }
            jobs.push(Job {
                claim: every_state,
                net: &nets[k],
            });
            // A wrong model changes only the step claims; the reset and the invariant do not
            // read a model, so they are left out of a sabotage run (the engine would accept them
            // and `conform` would take that for an accepted model).
            if sabotage.is_some() {
                continue;
            }
            let init = vec![false; params[k].state_bits()];
            let reset = Claim::reset(&reset_id, "", &rst, &init)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            let invariant: Claim = Claim::invariant(&inv_id, "", &rst)
                .with_predicate(&ranges[k])
                .into();
            let invariant = invariant
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job {
                claim: reset,
                net: &nets[k],
            });
            jobs.push(Job {
                claim: invariant,
                net: &nets[k],
            });
        }
        engine(&jobs)
    }

    fn pattern(&self) -> Result<Vec<PatternPart>, String> {
        let mut grid_runs = 0u64;
        // Part 2.  The spec machine alone, over a grid of parameters small enough to run every
        // one of them, plus the registered sets (800 x 525 included).
        let axes: Vec<Axis> = grid_axes();
        for h in &axes {
            for v in &axes {
                for (h_pos, v_pos) in [(false, false), (false, true), (true, false), (true, true)] {
                    let p = Params {
                        h: *h,
                        v: *v,
                        h_pos,
                        v_pos,
                    };
                    check_sequence(&p).map_err(|e| format!("part 2, grid {p:?}: {e}"))?;
                    grid_runs += 1;
                }
            }
        }
        let mut frame_clocks = 0u64;
        let mut states = 0u64;
        for (p, _) in &SETS {
            let seen = check_sequence(p).map_err(|e| format!("part 2, {p:?}: {e}"))?;
            frame_clocks += seen.clocks;
            states += heals_within_a_line(p)?;
        }
        let max_total = axes.iter().map(|a| a.total()).max().unwrap_or(0);
        // Part 3.  The netlist at the pins, from reset, for two whole frames.
        let mut pin_clocks = 0u64;
        for (p, _) in &SETS {
            pin_clocks += simulate_from_reset(p)?;
        }
        Ok(vec![
            PatternPart {
                part: 2,
                what: format!(
                    "the spec machine alone gives the sync run lengths and the line and frame totals of the closed form, the porches and picture read off its waveform, over this domain only: the {grid_runs}-set grid (visible 1..=3, front 0..=2, sync 1..=2, back 0..=2 on each axis, line and frame totals up to {max_total}, all four polarities) and the {} registered sets (800 x 525 included), two whole frames each ({frame_clocks} clocks), every pin on every clock; and from each of the {states} states of the registered sets the next h is below h_total, and the next v below v_total whenever line_end (an out-of-range counter heals within a line)",
                    SETS.len()
                ),
                rung: Rung::Exhaustive,
                how: "run of the spec machine against the counter-free closed form".to_string(),
            },
            PatternPart {
                part: 3,
                what: format!(
                    "the netlist simulated from the all-ones state (every flop 1), reset, then two whole frames ({pin_clocks} clocks over the {} registered sets, 840 000 of them for 800 x 525), every pin on every clock equals the closed form",
                    SETS.len()
                ),
                rung: Rung::Tested,
                how: "simulation of the flat netlist, compared with the closed form".to_string(),
            },
        ])
    }
}

/// Every state of a set (2^state_bits of them, in range or not): the spec machine's next `h` is
/// below `h_total` always, and its next `v` is below `v_total` whenever `line_end` is on.  So a
/// counter that sits above its total is back inside its range by the end of the line.  Returns
/// the number of states visited.
fn heals_within_a_line(p: &Params) -> Result<u64, String> {
    let hb = p.h_bits();
    let (h_total, v_total) = (p.h_total(), p.v_total());
    let states = 1u64 << p.state_bits();
    for s in 0..states {
        let (h, v) = (s & ((1 << hb) - 1), s >> hb);
        let (nh, nv) = machine_next(p, h, v);
        let line_end = h + 1 >= h_total;
        if nh >= h_total || (line_end && nv >= v_total) {
            return Err(format!(
                "part 2, {p:?}: state ({h}, {v}) goes to ({nh}, {nv}), outside the range"
            ));
        }
    }
    Ok(states)
}

/// The axes of the part 2 grid: visible 1 to 3, front 0 to 2, sync 1 to 2, back 0 to 2.
fn grid_axes() -> Vec<Axis> {
    let mut out = Vec::new();
    for visible in 1..=3 {
        for front in 0..=2 {
            for sync in 1..=2 {
                for back in 0..=2 {
                    out.push(axis(visible, front, sync, back));
                }
            }
        }
    }
    out
}

/// The word of a run of bits, bit 0 first.
fn word(bits: &[bool]) -> u64 {
    bits.iter()
        .enumerate()
        .map(|(i, &b)| u64::from(b) << i)
        .sum()
}

/// The pins in the layout of the module's outputs: `h`, `v`, `hsync`, `vsync`, `active`,
/// `line_end`, `frame_end`.
fn pins_of(p: &Params, out: &[bool]) -> Result<Pins, String> {
    let (hb, vb) = (p.h_bits(), p.v_bits());
    if out.len() != hb + vb + 5 {
        return Err(format!("the netlist has {} output bits", out.len()));
    }
    Ok(Pins {
        h: word(&out[..hb]),
        v: word(&out[hb..hb + vb]),
        hsync: out[hb + vb],
        vsync: out[hb + vb + 1],
        active: out[hb + vb + 2],
        line_end: out[hb + vb + 3],
        frame_end: out[hb + vb + 4],
    })
}

/// Part 3 for one parameter set: start the netlist in a state it should not be in (all flops 1),
/// hold the asynchronous reset for one clock (the pins must already show the reset state), release
/// it, and compare the pins with the closed form on every clock of two whole frames.  Returns the
/// number of clocks compared.
fn simulate_from_reset(p: &Params) -> Result<u64, String> {
    let (net, _) = module_as_top(p)?;
    let mut machine = Machine::new(&net).map_err(|e| format!("the netlist is invalid: {e:?}"))?;
    machine
        .set_state(&vec![true; net.flops.len()])
        .map_err(|e| format!("cannot set the state: {e}"))?;
    // input bits, port order: `clk` (ignored), `rst`
    let held = [false, true];
    let released = [false, false];
    let shown = machine
        .step(&held)
        .map_err(|e| format!("cannot step: {e}"))?;
    let want = frame_pins(p, 0);
    if pins_of(p, &shown)? != want {
        return Err(format!(
            "with reset held the netlist shows {shown:?}, not {want:?}"
        ));
    }
    let clocks = 2 * p.h_total() * p.v_total();
    for t in 0..clocks {
        let out = machine
            .step(&released)
            .map_err(|e| format!("cannot step: {e}"))?;
        let got = pins_of(p, &out)?;
        let want = frame_pins(p, t);
        if got != want {
            return Err(format!(
                "{p:?}: clock {t}: the netlist shows {got:?}, the closed form {want:?}"
            ));
        }
    }
    Ok(clocks)
}
