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
//! the all-zero reset image proves nothing about a shader that reads a stale value, and hides a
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
        }
    }

    /// Check the start position is on the screen.
    pub fn validate(&self) -> Result<(), LockstepError> {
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
        Mirror::new(array, rng.byte(), self.beam)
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
    /// A batch; refuses an empty one, more than 64 scenarios, or a position off the screen.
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
        self.scenarios.iter().try_for_each(Scenario::validate)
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
        let mut bad = ok;
        bad.beam.v = 525;
        let e = Batch::new(vec![bad], 10, 0).unwrap_err();
        assert!(e.to_string().contains("outside 800 x 525"), "{e}");
    }
}
