//! Descriptive timing statistics for two placements measured in matched blocks.
//!
//! Taking differences within each block preserves effects that would be lost
//! by separately summarizing the two arms. A positive difference is the time
//! saved by the alternative, measured in whole nanoseconds.

/// The two caller-observed durations from one matched block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingPair {
    pub baseline_ns: u64,
    pub alternative_ns: u64,
}

/// Nearest-rank quartiles of the per-block savings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedSavings {
    pub block_count: usize,
    pub lower_quartile_ns: i128,
    pub median_ns: i128,
    pub upper_quartile_ns: i128,
}

/// An observation batch outside the timing contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairedTimingError {
    /// Fewer than five or more than 1,024 blocks.
    BlockCount { count: usize },
    /// The first block where either arm has unresolved timing.
    ZeroDuration { index: usize },
}

impl std::fmt::Display for PairedTimingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BlockCount { count } => {
                write!(formatter, "expected 5 to 1024 blocks, got {count}")
            }
            Self::ZeroDuration { index } => {
                write!(formatter, "unresolved duration in block {index}")
            }
        }
    }
}

impl std::error::Error for PairedTimingError {}

/// Summarize 5 through 1,024 matched observations with positive durations.
///
/// Computes exact baseline-minus-alternative differences. The nearest-rank
/// median is the lower middle observation for even block counts. The quartiles
/// describe sample dispersion. Callers own the separate decisions about
/// timing confidence, memory admission, and whether to switch placement.
pub fn summarize_paired_timing(blocks: &[TimingPair]) -> Result<PairedSavings, PairedTimingError> {
    let block_count = blocks.len();
    if !(5..=1024).contains(&block_count) {
        return Err(PairedTimingError::BlockCount { count: block_count });
    }
    if let Some(index) = blocks
        .iter()
        .position(|pair| pair.baseline_ns == 0 || pair.alternative_ns == 0)
    {
        return Err(PairedTimingError::ZeroDuration { index });
    }

    let mut savings: Vec<_> = blocks
        .iter()
        .map(|pair| i128::from(pair.baseline_ns) - i128::from(pair.alternative_ns))
        .collect();
    savings.sort_unstable();

    // The input bound makes multiplication and ceil division exact in usize.
    let quartile = |numerator: usize| savings[(block_count * numerator).div_ceil(4) - 1];
    Ok(PairedSavings {
        block_count,
        lower_quartile_ns: quartile(1),
        median_ns: quartile(2),
        upper_quartile_ns: quartile(3),
    })
}
