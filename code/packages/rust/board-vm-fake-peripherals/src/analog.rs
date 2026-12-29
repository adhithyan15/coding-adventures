//! What an analog-to-digital converter sees on a pin.
//!
//! Samples are scaled to the full 16 bits, as `adc.read` returns them: 0 is
//! ground, 65535 is the reference voltage.

use crate::signal::noise;

/// The shape of the voltage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalogShape<'s> {
    Constant(u16),
    /// `from`, `from + step`, ... up to `to`, then start again.
    Ramp {
        from: u16,
        to: u16,
        step: u16,
    },
    /// Uniform noise in `mean ± spread`, cut at the rails.
    Noise {
        mean: u16,
        spread: u16,
    },
    /// Recorded samples; the last one repeats.
    Replay(&'s [u16]),
}

/// A source of samples.
#[derive(Debug, Clone, Copy)]
pub struct AnalogSource<'s> {
    shape: AnalogShape<'s>,
    seed: u64,
    taken: u64,
}

impl<'s> AnalogSource<'s> {
    /// A source with this shape.
    ///
    /// # Panics
    ///
    /// With an empty [`AnalogShape::Replay`]: it has no sample to give, and
    /// answering 0 would look like a real reading.
    pub const fn new(shape: AnalogShape<'s>, seed: u64) -> Self {
        assert!(!matches!(shape, AnalogShape::Replay([])), "empty replay");
        Self {
            shape,
            seed,
            taken: 0,
        }
    }

    /// The next sample.
    pub fn sample(&mut self) -> u16 {
        let n = self.taken;
        self.taken = self.taken.saturating_add(1);
        match self.shape {
            AnalogShape::Constant(value) => value,
            AnalogShape::Ramp { from, to, step } => {
                let step = u64::from(step.max(1));
                let steps = u64::from(to.saturating_sub(from)) / step + 1;
                from.saturating_add(((n % steps) * step) as u16)
            }
            AnalogShape::Noise { mean, spread } => {
                let width = 2 * u64::from(spread) + 1;
                let value =
                    i64::from(mean) - i64::from(spread) + (noise(self.seed, 0, n) % width) as i64;
                value.clamp(0, i64::from(u16::MAX)) as u16
            }
            AnalogShape::Replay(samples) => {
                // Not empty: `new` checked.
                let last = samples.len() - 1;
                samples[usize::try_from(n).map_or(last, |n| n.min(last))]
            }
        }
    }
}
