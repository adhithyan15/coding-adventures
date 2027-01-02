//! # Scenarios and batches: what one simulator lane runs
//!
//! The HNL simulator evaluates 64 copies of the chip at once ("simulator lanes", not to be
//! confused with the GPU's four lanes). The harness uses that to run **up to 64 independent
//! scenarios per pass**. A [`Scenario`] says, for one simulator lane:
//!
//! ```text
//!   image   the shader (its ROM is the rotated image)           golden / past-END / random
//!   beam    where the scan starts: (h', v') and the frame f     so a late line costs nothing
//!   dirty   Some(seed): scramble r0..r3, moff, c, d, done, ir   registers are NOT cleared per group
//!   hold    the hold pin over time                              exercises the f synchroniser
//! ```
//!
//! A [`Batch`] is up to 64 scenarios run for the same number of clocks.
//!
//! ## Dirty is the normal case
//!
//! Spec 2.5: registers, `c` and `d` are reset only by `rst`, never cleared per group, and
//! `ir` and `done` start wherever the last clock left them. A lock-step that always starts from
//! the all-zero reset image shows nothing about a shader that reads a stale value, and hides a
//! flop that ignores its reset. So the start state of a dirty scenario is random, and the
//! scramble-then-reset check of the run scrambles every one of the 229 flops.

use ingotg1_isa::reference::Golden;
use ingotg1_isa::state::ArrayScalar;
use ingotg1_isa::ShaderImage;

use crate::beam::{Beam, H_TOTAL, V_TOTAL};
use crate::error::LockstepError;
use crate::mirror::Mirror;
use crate::rng::Rng;

/// The most scenarios one batch holds: the simulator's lane count.
pub const MAX_SCENARIOS: usize = 64;

/// The most clocks one batch may run. The reference keeps one row of expected flop and pin words
/// per clock (about 250 words of 8 bytes), so an unbounded `clocks` would be an unbounded
/// allocation; 16,384 clocks (20 screen lines) is 33 MB and far more than any run here needs
/// (the longest is 1,700). [`Batch::validate`] refuses more.
pub const MAX_CLOCKS: u64 = 16_384;

/// The hold pin over time (`uio_in[6]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Never asserted.
    Off,
    /// Asserted for the whole run.
    On,
    /// Asserted on clocks `from <= n < to`.
    Window {
        /// First clock with the pin high.
        from: u64,
        /// First clock with the pin low again.
        to: u64,
    },
}

impl Hold {
    /// The pin value on clock `n` (the value present when the edge leaving `S_n` happens).
    pub fn at(&self, n: u64) -> bool {
        match *self {
            Hold::Off => false,
            Hold::On => true,
            Hold::Window { from, to } => (from..to).contains(&n),
        }
    }
}

/// One simulator lane's run.
#[derive(Clone, Debug)]
pub struct Scenario {
    /// A name for reports.
    pub name: String,
    /// The shader.
    pub image: ShaderImage,
    /// If the shader is a golden and a valid one (spec 2.5), the colours the closed form gives
    /// are checked against the model on every clean pixel.
    pub golden: Option<Golden>,
    /// The start position of the scan and the frame counter.
    pub beam: Beam,
    /// `Some(seed)` scrambles the start state; `None` starts from the reset image.
    pub dirty: Option<u64>,
    /// The hold pin.
    pub hold: Hold,
    /// True if the run is entered by releasing reset alone, with no state loaded: the start-up
    /// exception of spec 4.6 is then executed. Needs a clean start at `Beam::default()`, and
    /// every scenario of a batch must agree ([`Batch::validate`]).
    pub from_reset: bool,
}

impl Scenario {
    /// A scenario that starts at `beam`, clean, with no hold.
    pub fn new(name: impl Into<String>, image: ShaderImage, beam: Beam) -> Scenario {
        Scenario {
            name: name.into(),
            image,
            golden: None,
            beam,
            dirty: None,
            hold: Hold::Off,
            from_reset: false,
        }
    }

    /// Check the start position is on the screen (and, for a reset entry, that it is the reset
    /// state).
    pub fn validate(&self) -> Result<(), LockstepError> {
        if self.from_reset && (self.dirty.is_some() || self.beam != Beam::default()) {
            return Err(LockstepError::Scenario(format!(
                "{:?}: a reset entry starts clean at the reset beam position",
                self.name
            )));
        }
        if self.beam.h >= H_TOTAL || self.beam.v >= V_TOTAL {
            return Err(LockstepError::Scenario(format!(
                "{:?}: beam ({}, {}) outside {H_TOTAL} x {V_TOTAL}",
                self.name, self.beam.h, self.beam.v
            )));
        }
        Ok(())
    }

    /// The state the run is loaded with: all zero, or scrambled by the scenario's seed.
    pub fn start(&self) -> Mirror {
        let Some(seed) = self.dirty else {
            return Mirror::new(ArrayScalar::default(), 0, self.beam);
        };
        let mut rng = Rng::new(seed);
        let mut array = ArrayScalar::default();
        for lane in &mut array.lanes {
            for r in &mut lane.r {
                *r = rng.byte();
            }
            lane.moff = rng.flag();
            lane.c = rng.byte() & 63;
            lane.d = rng.byte() & 63;
        }
        array.done = rng.flag();
        let mut m = Mirror::new(array, rng.byte(), self.beam);
        // The twelve flops that are not array state: drawn after everything above, so the array of
        // a seed is the same as before they were scrambled.
        m.colour = rng.byte() & 63;
        m.hs = rng.flag();
        m.vs = rng.flag();
        m.grp = rng.flag();
        m.frm = rng.flag();
        m.hold_a = rng.flag();
        m.hold_s = rng.flag();
        m
    }
}

/// Up to 64 scenarios run together for `clocks` clocks.
#[derive(Clone, Debug)]
pub struct Batch {
    /// The scenarios, simulator lane `i` running `scenarios[i]`.
    pub scenarios: Vec<Scenario>,
    /// Clock edges to run.
    pub clocks: u64,
    /// Seed of the all-flop scramble of the reset check.
    pub seed: u64,
}

impl Batch {
    /// A batch; refuses an empty one, more than 64 scenarios, more than [`MAX_CLOCKS`] clocks,
    /// mixed reset and loaded entries, or a position off the screen.
    pub fn new(scenarios: Vec<Scenario>, clocks: u64, seed: u64) -> Result<Batch, LockstepError> {
        let batch = Batch {
            scenarios,
            clocks,
            seed,
        };
        batch.validate()?;
        Ok(batch)
    }

    /// The checks of [`Batch::new`], for a batch built field by field (the fields are public).
    pub fn validate(&self) -> Result<(), LockstepError> {
        if self.scenarios.is_empty() || self.scenarios.len() > MAX_SCENARIOS {
            return Err(LockstepError::Scenario(format!(
                "{} scenarios (1..={MAX_SCENARIOS} expected)",
                self.scenarios.len()
            )));
        }
        if self.clocks > MAX_CLOCKS {
            return Err(LockstepError::Scenario(format!(
                "{} clocks (at most {MAX_CLOCKS})",
                self.clocks
            )));
        }
        let resets = self.scenarios.iter().filter(|s| s.from_reset).count();
        if resets != 0 && resets != self.scenarios.len() {
            return Err(LockstepError::Scenario(
                "a batch is entered by reset in every scenario or in none".into(),
            ));
        }
        self.scenarios.iter().try_for_each(Scenario::validate)
    }

    /// True if the batch is entered by releasing reset, with no state loaded.
    pub fn from_reset(&self) -> bool {
        !self.scenarios.is_empty() && self.scenarios.iter().all(|s| s.from_reset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> ShaderImage {
        ShaderImage::new(&[0x83, 0xFF]).unwrap()
    }

    #[test]
    fn hold_windows() {
        assert!(!Hold::Off.at(5));
        assert!(Hold::On.at(5));
        let w = Hold::Window { from: 3, to: 6 };
        assert!(!w.at(2) && w.at(3) && w.at(5) && !w.at(6));
    }

    #[test]
    fn a_clean_start_is_the_reset_image_and_a_dirty_one_is_not() {
        let beam = Beam { h: 5, v: 6, f: 7 };
        let clean = Scenario::new("c", image(), beam).start();
        assert_eq!(clean.array, ArrayScalar::default());
        assert_eq!((clean.ir, clean.beam), (0, beam));
        let mut s = Scenario::new("d", image(), beam);
        s.dirty = Some(99);
        let dirty = s.start();
        assert_ne!(dirty.array, ArrayScalar::default());
        assert!(dirty.array.lanes.iter().all(|l| l.c < 64 && l.d < 64));
        assert_eq!(dirty.array, s.start().array, "deterministic");
        s.dirty = Some(100);
        assert_ne!(dirty.array, s.start().array, "seed matters");
    }

    #[test]
    fn batches_refuse_bad_shapes() {
        let ok = Scenario::new("ok", image(), Beam::default());
        assert!(Batch::new(vec![ok.clone()], 10, 0).is_ok());
        assert!(matches!(
            Batch::new(vec![], 10, 0),
            Err(LockstepError::Scenario(_))
        ));
        assert!(matches!(
            Batch::new(vec![ok.clone(); 65], 10, 0),
            Err(LockstepError::Scenario(_))
        ));
        assert!(Batch::new(vec![ok.clone(); 64], 10, 0).is_ok());
        let mut bad = ok.clone();
        bad.beam.h = 800;
        assert!(matches!(
            Batch::new(vec![bad], 10, 0),
            Err(LockstepError::Scenario(_))
        ));
        let mut bad = ok.clone();
        bad.beam.v = 525;
        let e = Batch::new(vec![bad], 10, 0).unwrap_err();
        assert!(e.to_string().contains("outside 800 x 525"), "{e}");
    }

    #[test]
    fn clocks_are_bounded() {
        let ok = Scenario::new("ok", image(), Beam::default());
        assert!(Batch::new(vec![ok.clone()], MAX_CLOCKS, 0).is_ok());
        let e = Batch::new(vec![ok], MAX_CLOCKS + 1, 0).unwrap_err();
        assert!(matches!(e, LockstepError::Scenario(_)));
        assert!(e.to_string().contains("clocks"), "{e}");
    }

    #[test]
    fn a_reset_entry_is_clean_at_the_reset_beam_and_never_mixed() {
        let mut r = Scenario::new("r", image(), Beam::default());
        r.from_reset = true;
        let plain = Scenario::new("p", image(), Beam::default());
        assert!(Batch::new(vec![r.clone()], 10, 0).unwrap().from_reset());
        assert!(!Batch::new(vec![plain.clone()], 10, 0).unwrap().from_reset());
        assert!(Batch::new(vec![r.clone(), plain], 10, 0).is_err());
        let mut dirty = r.clone();
        dirty.dirty = Some(1);
        assert!(Batch::new(vec![dirty], 10, 0).is_err());
        let mut moved = r;
        moved.beam.h = 3;
        assert!(Batch::new(vec![moved], 10, 0).is_err());
    }

    #[test]
    fn a_dirty_start_scrambles_the_twelve_flops_outside_the_array_too() {
        let mut seen = [false; 7];
        for seed in 0..64 {
            let mut s = Scenario::new("d", image(), Beam::default());
            s.dirty = Some(seed);
            let m = s.start();
            assert!(m.colour < 64);
            seen[0] |= m.colour != 0;
            seen[1] |= m.hs;
            seen[2] |= m.vs;
            seen[3] |= m.grp;
            seen[4] |= m.frm;
            seen[5] |= m.hold_a;
            seen[6] |= m.hold_s;
        }
        assert!(seen.iter().all(|&b| b), "{seen:?}");
        let clean = Scenario::new("c", image(), Beam::default()).start();
        assert_eq!(clean.colour, 0);
        assert!(!(clean.hs || clean.vs || clean.grp || clean.frm || clean.hold_a || clean.hold_s));
    }
}
