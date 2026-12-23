//! Time, as a capability the caller hands in, and the sampling loop.

use crate::stats::{summarise, Summary};

/// A monotonic clock in nanoseconds. The program's `main` supplies the real
/// one; tests supply one that advances by a known step.
pub trait Clock {
    fn now_ns(&mut self) -> u64;
}

/// How much to measure.
#[derive(Clone, Copy, Debug)]
pub struct Sampling {
    /// Samples per measurement.
    pub samples: usize,
    /// Each sample repeats the operation until at least this long has passed.
    pub min_sample_ns: u64,
}

/// Nanoseconds per call of `op`, one value per sample. The first call is a
/// warm-up and is not timed, so that lazy caches are built.
///
/// # Errors
///
/// The first error `op` returns: a failed call is never timed as a fast one.
pub fn measure(
    clock: &mut dyn Clock,
    sampling: Sampling,
    op: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Summary, String> {
    op()?;
    let mut samples = Vec::with_capacity(sampling.samples);
    for _ in 0..sampling.samples.max(1) {
        let start = clock.now_ns();
        let mut calls = 0_u64;
        loop {
            op()?;
            calls += 1;
            let elapsed = clock.now_ns().saturating_sub(start);
            if elapsed >= sampling.min_sample_ns {
                samples.push(elapsed as f64 / calls as f64);
                break;
            }
        }
    }
    summarise(&samples).ok_or_else(|| "no samples".to_owned())
}
