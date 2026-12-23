//! Security bounds, numeric hygiene validators, allocation tracking, and
//! fail-closed errors for `audio-routing-graph` (`AUD08`).
//!
//! Every public graph mutation, PDC solver call, delay-line buffer, and
//! automation lane enforces upfront resource limits, checked integer
//! arithmetic, and Flush-to-Zero (FTZ) floating-point canonicalization:
//!
//! - **CWE-20 (Improper Input Validation)**: Rejects `NaN`, `±Inf`, and
//!   out-of-range magnitudes (`MAX_SAMPLE_AMPLITUDE`, `MAX_AUTOMATION_VALUE`,
//!   `MAX_GAIN`), and flushes `-0.0` and subnormal magnitudes
//!   (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
//! - **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
//!   Checked `u64`, `u128`, and `usize` arithmetic before every latency sum,
//!   index calculation, and heap allocation, plus cumulative [`MAX_ALLOC_BYTES`].
//! - **CWE-369 (Divide By Zero)**: Explicit [`RoutingError::ZeroDivision`] on
//!   zero-span automation intervals and zero divisors.
//! - **CWE-400 / CWE-407 (Resource Exhaustion)**: Strict caps on nodes
//!   (`512`), edges (`4096`), ports per node (`64`), channels (`16`), latency
//!   samples (`1_048_576`), automation points (`65_536`), block frames
//!   (`65_536`), Bezier iterations (`64`), and `WorkBudget` (`2^28`).
//! - **CWE-674 / CWE-835 (Unbounded Recursion / Infinite Loops)**: Zero
//!   recursion anywhere in the crate; cycle checks, Kahn topological sort,
//!   longest-path PDC, and CubicBezier solvers are strictly iterative and bounded.

use std::error::Error;
use std::fmt;

/// Maximum nodes permitted in a [`crate::RoutingGraph`] (**CWE-400**: `512`).
pub const MAX_NODES: usize = 512;

/// Maximum directed edges permitted in a [`crate::RoutingGraph`] (**CWE-400**: `4096`).
pub const MAX_EDGES: usize = 4096;

/// Maximum ports permitted on a single node (**CWE-400**: `64`).
pub const MAX_PORTS_PER_NODE: usize = 64;

/// Minimum supported audio channel count (`1`).
pub const MIN_CHANNELS: usize = 1;

/// Maximum supported audio channel count (**CWE-400**: `16`).
pub const MAX_CHANNELS: usize = 16;

/// Maximum per-node latency and total graph PDC latency in samples (**CWE-400**: `2^20 = 1,048,576`).
pub const MAX_LATENCY_SAMPLES: u64 = 1_048_576;

/// Maximum breakpoints permitted per [`crate::AutomationLane`] (**CWE-400**: `65,536`).
pub const MAX_AUTOMATION_POINTS: usize = 65_536;

/// Maximum frames permitted in a single delay-line or automation block call (**CWE-400**: `65,536`).
pub const MAX_RENDER_BLOCK_FRAMES: usize = 65_536;

/// Maximum Newton-Raphson / bisection iterations for `CubicBezier` (**CWE-835**: `64`).
pub const MAX_BEZIER_ITERATIONS: usize = 64;

/// Maximum work units permitted in a [`crate::WorkBudget`] (**CWE-400**: `2^28`).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Cumulative tracked allocation limit in bytes (**CWE-789**: `128 MiB`).
pub const MAX_ALLOC_BYTES: usize = 134_217_728;

/// Maximum absolute audio sample amplitude accepted on input (**CWE-20**: `1.0e6`).
pub const MAX_SAMPLE_AMPLITUDE: f64 = 1.0e6;

/// Maximum absolute automation value accepted on input (**CWE-20**: `1.0e6`).
pub const MAX_AUTOMATION_VALUE: f64 = 1.0e6;

/// Maximum linear gain accepted on routing/alignment helpers (**CWE-20**: `16.0`).
pub const MAX_GAIN: f64 = 16.0;

/// Flush-to-zero threshold below which magnitudes canonicalize to `+0.0` (**CWE-20**: `1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Maximum byte length accepted for port and node labels (**CWE-400**: `64`).
pub const MAX_LABEL_BYTES: usize = 64;

/// Fail-closed error returned by all `audio-routing-graph` operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingError {
    /// A parameter failed finite, domain, or monotonicity validation.
    InvalidParameter {
        /// Offending parameter name.
        field: &'static str,
        /// Human-readable validation failure reason.
        reason: String,
    },
    /// A divisor or segment length was zero (**CWE-369**).
    ZeroDivision {
        /// Name of the zero-valued divisor or span.
        field: &'static str,
    },
    /// Checked integer arithmetic overflowed or underflowed (**CWE-190 / CWE-191**).
    ArithmeticOverflow {
        /// Operation context where overflow occurred.
        context: &'static str,
    },
    /// A bounded resource cap (`MAX_NODES`, `MAX_EDGES`, `MAX_LATENCY_SAMPLES`, etc.) was exceeded.
    LimitExceeded {
        /// Name of the violated constant.
        limit: &'static str,
        /// Observed value.
        actual: u64,
        /// Permitted maximum.
        max: u64,
    },
    /// An index, rank, sample position, or latency relationship was out of bounds.
    OutOfBounds {
        /// Bounds check context.
        context: &'static str,
    },
    /// Adding an edge or compiling the graph encountered a directed cycle (**CWE-674 / CWE-835**).
    CycleDetected {
        /// Source node ID of the offending edge (or `0` during batch solve).
        source: u64,
        /// Target node ID of the offending edge (or `0` during batch solve).
        target: u64,
    },
    /// An identical `(src_node, src_port, dst_node, dst_port)` edge already exists.
    DuplicateEdge {
        /// Source node ID.
        source: u64,
        /// Source port index.
        source_port: u32,
        /// Destination node ID.
        target: u64,
        /// Destination port index.
        target_port: u32,
    },
    /// Port direction, signal kind (`Audio`/`Midi`/`Sidechain`), or channel count was incompatible.
    PortMismatch {
        /// Incompatible port detail.
        reason: String,
    },
    /// Referenced node, port, or edge identifier does not exist in the graph.
    NotFound {
        /// Entity kind (`"node"`, `"port"`, or `"edge"`).
        kind: &'static str,
        /// Missing identifier value.
        id: u64,
    },
    /// Requested work exceeded the remaining [`crate::WorkBudget`] (**CWE-400 / CWE-407**).
    WorkBudgetExhausted {
        /// Work units requested.
        requested: u64,
        /// Work units remaining at failure.
        remaining: u64,
    },
}

impl fmt::Display for RoutingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter `{field}`: {reason}")
            }
            Self::ZeroDivision { field } => {
                write!(f, "zero division in `{field}`")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "checked arithmetic overflow in {context}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::OutOfBounds { context } => {
                write!(f, "out-of-bounds value in {context}")
            }
            Self::CycleDetected { source, target } => {
                write!(f, "routing cycle detected between node {source} and node {target}")
            }
            Self::DuplicateEdge {
                source,
                source_port,
                target,
                target_port,
            } => {
                write!(
                    f,
                    "duplicate edge {source}:{source_port} -> {target}:{target_port}"
                )
            }
            Self::PortMismatch { reason } => {
                write!(f, "port mismatch: {reason}")
            }
            Self::NotFound { kind, id } => {
                write!(f, "{kind} {id} not found")
            }
            Self::WorkBudgetExhausted {
                requested,
                remaining,
            } => {
                write!(
                    f,
                    "work budget exhausted: requested {requested} units with {remaining} remaining"
                )
            }
        }
    }
}

impl Error for RoutingError {}

/// Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`,
/// rejecting `NaN` and `±Inf` (**CWE-20**).
#[inline]
pub fn flush_ftz_f64(value: f64) -> Result<f64, RoutingError> {
    if !value.is_finite() {
        return Err(RoutingError::InvalidParameter {
            field: "value",
            reason: format!("must be finite, got {value}"),
        });
    }
    if value == 0.0 || value.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(value)
    }
}

/// Validate a finite `f64` value against `|value| <= max_abs` and apply FTZ
/// canonicalization (**CWE-20**).
#[inline]
pub fn canonicalize_f64(
    field: &'static str,
    value: f64,
    max_abs: f64,
) -> Result<f64, RoutingError> {
    if !value.is_finite() {
        return Err(RoutingError::InvalidParameter {
            field,
            reason: format!("must be finite, got {value}"),
        });
    }
    if value.abs() > max_abs {
        return Err(RoutingError::InvalidParameter {
            field,
            reason: format!("magnitude |{value}| exceeds limit {max_abs}"),
        });
    }
    if value == 0.0 || value.abs() < SUBNORMAL_THRESHOLD {
        Ok(0.0)
    } else {
        Ok(value)
    }
}

/// Validate a channel count within `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`).
pub fn validate_channel_count(channels: usize) -> Result<usize, RoutingError> {
    if channels < MIN_CHANNELS {
        return Err(RoutingError::InvalidParameter {
            field: "channels",
            reason: "channel count must be >= 1".to_string(),
        });
    }
    if channels > MAX_CHANNELS {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        });
    }
    Ok(channels)
}

/// Compute `count * elem_size` with checked `usize` arithmetic and verify it
/// does not exceed [`MAX_ALLOC_BYTES`] (**CWE-190 / CWE-789**).
pub fn checked_alloc_bytes(
    count: usize,
    elem_size: usize,
    context: &'static str,
) -> Result<usize, RoutingError> {
    let bytes = count
        .checked_mul(elem_size)
        .ok_or(RoutingError::ArithmeticOverflow { context })?;
    if bytes > MAX_ALLOC_BYTES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: bytes as u64,
            max: MAX_ALLOC_BYTES as u64,
        });
    }
    Ok(bytes)
}

/// Cumulative heap allocation byte counter bounded by [`MAX_ALLOC_BYTES`].
///
/// Tracks total bytes reserved across graph nodes, edges, delay-line buffers,
/// and automation lanes so aggregate memory never exceeds the security cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AllocTracker {
    allocated_bytes: usize,
}

impl AllocTracker {
    /// Create a fresh tracker with `0` allocated bytes.
    #[inline]
    pub const fn new() -> Self {
        Self { allocated_bytes: 0 }
    }

    /// Total bytes currently reserved under this tracker.
    #[inline]
    pub const fn allocated_bytes(&self) -> usize {
        self.allocated_bytes
    }

    /// Remaining bytes available before [`MAX_ALLOC_BYTES`].
    #[inline]
    pub const fn remaining_bytes(&self) -> usize {
        MAX_ALLOC_BYTES.saturating_sub(self.allocated_bytes)
    }

    /// Verify upfront that `bytes` can be reserved without exceeding [`MAX_ALLOC_BYTES`].
    #[inline]
    pub fn check_reserve(&self, bytes: usize) -> Result<usize, RoutingError> {
        let next = self
            .allocated_bytes
            .checked_add(bytes)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "cumulative allocation bytes",
            })?;
        if next > MAX_ALLOC_BYTES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: next as u64,
                max: MAX_ALLOC_BYTES as u64,
            });
        }
        Ok(next)
    }

    /// Reserve `bytes`, failing closed without mutating `self` if the cap would be exceeded.
    #[inline]
    pub fn reserve(&mut self, bytes: usize) -> Result<(), RoutingError> {
        let next = self.check_reserve(bytes)?;
        self.allocated_bytes = next;
        Ok(())
    }

    /// Release `bytes` previously reserved when buffers or entities are removed.
    #[inline]
    pub fn release(&mut self, bytes: usize) {
        self.allocated_bytes = self.allocated_bytes.saturating_sub(bytes);
    }
}
