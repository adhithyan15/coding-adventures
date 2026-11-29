//! # Window Cadence & Deterministic Input Streams (`UI11b`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! zero-heap-allocation hot-path substrate extending `window-core` (`UI11`),
//! `game-clock` (`GAME10`), and `game-input-frame` (`GBL-050`) per `GAME00` §4.2 & §8.
//!
//! ## Architectural Overview
//!
//! ```text
//!   Caller Monotonic Clock (now_ns: u64)
//!         │
//!         ▼
//!   [ CadenceScheduler ] ── vsync phase-lock + game-clock accumulator ──► CadenceStepOutput
//!         │                                                                 (sim_ticks_to_run,
//!         │                                                                  alpha, telemetry)
//!         ▼
//!   Sub-ms RawInputSample[] (Keyboard / Pointer / Gamepad i16|f64)
//!         │
//!         ▼
//!   [ InputNormalizer ] ─── DeadzoneConfig (axial + radial + curve) ───► GameInputFrame /
//!         │                 + game_input_frame::reduce_frame               ActionFrame
//!         ▼
//!   [ InputStreamRecorder ] ── WCIS v1 hardened binary codec ──────────► Bit-Exact Replay
//!                              (magic, version, bounds, FNV-1a)          (replay_stream_verify)
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json` with zero `std::time::Instant`, `SystemTime`,
//!   filesystem, network, process, or threading access. Every timing call takes
//!   a caller-supplied monotonic `now_ns: u64`.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero `libm` Drift:** Deadzone square roots, cubic response curves, and
//!   symmetric `i16` quantization use pure IEEE-754 arithmetic (`+`, `-`, `*`,
//!   `/`, bit-masking) with zero `std` `libm` calls.
//! * **Hardened Against Hostile Inputs:** Rejects `NaN` / non-canonical `NaN` /
//!   `±Inf` / subnormal-invalid / out-of-range scalars (`CWE-20`), non-monotonic
//!   timestamps, zero or oversized refresh rates (`1..=1000` Hz), spiral-of-death
//!   delta bombs (`max_catchup_ticks <= 1024`, `CWE-400` / `CWE-835`), and
//!   truncated/corrupted/oversized stream blobs (`CWE-125` / `CWE-400` / `CWE-502`).
//! * **Atomic Rollback on `Err`:** Every mutating method validates all inputs and
//!   computes candidate state in local stack temporaries before committing, so
//!   any error leaves scheduler, normalizer, recorder, and caller output slices
//!   byte-for-byte unchanged.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;
mod helpers;

pub use capabilities::PureCapabilities;
pub use game_clock::{
    advance_frame, new_clock, validate_state, ClockError, ClockStepResult, GameClockConfig,
    GameClockState, DEFAULT_120HZ_DT_NS, DEFAULT_60HZ_DT_NS, DEFAULT_MAX_FRAME_DELTA_NS,
    DEFAULT_MAX_FRAME_STEPS, HARD_MAX_DELTA_NS, HARD_MAX_FRAME_STEPS, NS_PER_SECOND,
};
pub use game_input_frame::{
    reduce_frame, ActionChange, ActionFrame, AxisActionId, ButtonActionId, FrameError, InputState,
    PlayerId, AXIS_SLOT_COUNT, BUTTON_SLOT_COUNT, MAX_CHANGES,
};
pub use window_core::{ElementState, ModifiersState, PointerButton};

use helpers::{
    abs_f64, canon_zero, check_curve_scalar, check_deadzone_scalar, check_pointer_scalar,
    check_range, fnv1a_mix_bytes, fnv1a_mix_f64, fnv1a_mix_i16, fnv1a_mix_u16, fnv1a_mix_u32,
    fnv1a_mix_u64, pure_sqrt_f64, quantize_pointer_to_i16, quantize_unit_to_i16, ByteReader,
    ByteWriter, FNV_OFFSET,
};

// ---------------------------------------------------------------------------
// Public Type Aliases & Constants
// ---------------------------------------------------------------------------

/// 64-bit button action mask matching `game_input_frame`'s 64 button slots (`0..=63`).
pub type ActionMask = u64;

/// Fixed 16-slot symmetric `i16` axis array (`-32767..=32767`) matching `game_input_frame`.
pub type AxisArray = [i16; AXIS_SLOT_COUNT];

/// Four-byte WCIS stream format magic header (`*b"WCIS"`).
pub type StreamMagic = [u8; 4];

/// Minimum supported display refresh rate in Hz (`1` Hz).
pub const MIN_REFRESH_HZ: u16 = 1;

/// Maximum supported display refresh rate in Hz (`1000` Hz, `CWE-400`).
pub const MAX_REFRESH_HZ: u16 = 1000;

/// Default maximum simulation catch-up ticks allowed per cadence step (`8`).
pub const DEFAULT_MAX_CATCHUP_TICKS: u32 = DEFAULT_MAX_FRAME_STEPS;

/// Hard upper bound on simulation catch-up ticks allowed per cadence step (`1024`).
pub const HARD_MAX_CATCHUP_TICKS: u32 = HARD_MAX_FRAME_STEPS;

/// Default vsync phase-lock snap tolerance in nanoseconds (`500_000` ns = `0.5 ms`).
pub const DEFAULT_VSYNC_PHASE_LOCK_NS: u64 = 500_000;

/// Maximum permitted radial or axial deadzone (`0.95`, preserving `>= 0.05` scale denominator, `CWE-369`).
pub const MAX_DEADZONE: f64 = 0.95;

/// Default radial thumbstick deadzone (`0.15`).
pub const DEFAULT_RADIAL_DEADZONE: f64 = 0.15;

/// Default axial thumbstick/trigger deadzone (`0.05`).
pub const DEFAULT_AXIAL_DEADZONE: f64 = 0.05;

/// Default cubic response curve blend factor (`0.35`, in `[0.0, 1.0]`).
pub const DEFAULT_SENSITIVITY_CURVE: f64 = 0.35;

/// Maximum finite pointer coordinate/delta magnitude (`1_000_000.0`, `CWE-20`).
pub const MAX_POINTER_COORD: f64 = 1_000_000.0;

/// Default pointer position normalization divisor (`1024.0` logical px -> full scale).
pub const DEFAULT_POINTER_POS_SCALE: f64 = 1024.0;

/// Default pointer delta normalization divisor (`128.0` logical px -> full scale).
pub const DEFAULT_POINTER_DELTA_SCALE: f64 = 128.0;

/// Maximum pointer normalization scale divisor (`1_000_000.0`).
pub const MAX_POINTER_SCALE: f64 = 1_000_000.0;

/// Maximum keyboard scancode-to-button bindings stored in [`InputNormalizer`] (`64`).
pub const MAX_KEY_BINDINGS: usize = 64;

/// Maximum [`RawInputSample`] entries accepted in a single normalization batch (`256`, `CWE-400`).
pub const MAX_SAMPLE_BATCH: usize = 256;

/// Maximum frames stored in [`InputStreamRecorder`] (`65_536`, `CWE-400`).
pub const MAX_STREAM_FRAMES: usize = 65_536;

/// Magic bytes identifying a `WCIS` v1 deterministic input stream blob.
pub const STREAM_MAGIC: StreamMagic = *b"WCIS";

/// Binary input stream format version (`1`).
pub const STREAM_VERSION: u32 = 1;

/// Exact byte length of a `WCIS` v1 binary stream header (`56` bytes).
pub const STREAM_HEADER_BYTES: usize = 56;

/// Exact byte length of one `WCIS` v1 binary stream frame (`80` bytes).
pub const STREAM_FRAME_BYTES: usize = 80;

/// Exact byte length of the `WCIS` v1 FNV-1a 64-bit trailer (`8` bytes).
pub const STREAM_TRAILER_BYTES: usize = 8;

/// Maximum valid `WCIS` v1 stream blob byte length (`5_242_944` bytes).
pub const MAX_STREAM_BYTES: usize =
    STREAM_HEADER_BYTES + MAX_STREAM_FRAMES * STREAM_FRAME_BYTES + STREAM_TRAILER_BYTES;

/// Axis slot index for gamepad left stick X (`0`).
pub const AXIS_GAMEPAD_LEFT_X: u8 = 0;
/// Axis slot index for gamepad left stick Y (`1`).
pub const AXIS_GAMEPAD_LEFT_Y: u8 = 1;
/// Axis slot index for gamepad right stick X (`2`).
pub const AXIS_GAMEPAD_RIGHT_X: u8 = 2;
/// Axis slot index for gamepad right stick Y (`3`).
pub const AXIS_GAMEPAD_RIGHT_Y: u8 = 3;
/// Axis slot index for gamepad left trigger (`4`).
pub const AXIS_GAMEPAD_LEFT_TRIGGER: u8 = 4;
/// Axis slot index for gamepad right trigger (`5`).
pub const AXIS_GAMEPAD_RIGHT_TRIGGER: u8 = 5;
/// Axis slot index for normalized pointer X position (`6`).
pub const AXIS_POINTER_POS_X: u8 = 6;
/// Axis slot index for normalized pointer Y position (`7`).
pub const AXIS_POINTER_POS_Y: u8 = 7;
/// Axis slot index for normalized pointer X delta (`8`).
pub const AXIS_POINTER_DELTA_X: u8 = 8;
/// Axis slot index for normalized pointer Y delta (`9`).
pub const AXIS_POINTER_DELTA_Y: u8 = 9;

// ---------------------------------------------------------------------------
// Error Enum
// ---------------------------------------------------------------------------

/// Typed failure modes for every fallible operation in `window-cadence-input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CadenceInputError {
    /// Display refresh rate is outside `1..=1000` Hz (`CWE-20` / `CWE-369` / `CWE-400`).
    InvalidRefreshRate,
    /// Catch-up tick cap is outside `1..=HARD_MAX_CATCHUP_TICKS` (`CWE-400` / `CWE-835`).
    InvalidMaxCatchupTicks,
    /// Fixed simulation tick interval or frame delta limit is invalid (`CWE-20` / `CWE-369`).
    InvalidTickInterval,
    /// Caller timestamp decreased relative to the previously observed monotonic timestamp (`CWE-20`).
    NonMonotonicTimestamp,
    /// Floating-point input is `NaN` or `±Infinity` (`CWE-20`).
    NonFiniteInput,
    /// Numeric value or player identity violates bounded domain constraints (`CWE-20` / `CWE-400`).
    ValueOutOfBounds,
    /// Deadzone or curve parameter is outside `[0.0, 0.95]` / `[0.0, 1.0]` (`CWE-369`).
    InvalidDeadzone,
    /// Button action slot is outside `0..64` (`CWE-125`).
    InvalidButtonSlot,
    /// Axis action slot is outside `0..16` (`CWE-125`).
    InvalidAxisSlot,
    /// Batch exceeds `MAX_SAMPLE_BATCH` or emits more than `MAX_CHANGES` (`256`) changes (`CWE-400`).
    TooManyChanges,
    /// Key-binding table reached `MAX_KEY_BINDINGS` (`64`, `CWE-400`).
    TooManyBindings,
    /// Caller-provided output slice or pre-allocated recorder capacity is too small (`CWE-125`).
    BufferTooSmall,
    /// Stream capacity or frame count exceeds `MAX_STREAM_FRAMES` (`65_536`, `CWE-400`).
    StreamFull,
    /// Binary stream header, length, checksum, reserved bytes, or frame payload is invalid (`CWE-20` / `CWE-502`).
    StreamCorrupt,
    /// Checked integer arithmetic overflow (`CWE-190`).
    ArithmeticOverflow,
    /// Underlying `game-clock` accumulator error (`CWE-190` / `CWE-400`).
    ClockFailure,
}

impl std::fmt::Display for CadenceInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRefreshRate => {
                write!(
                    f,
                    "refresh rate must be in {MIN_REFRESH_HZ}..={MAX_REFRESH_HZ} Hz"
                )
            }
            Self::InvalidMaxCatchupTicks => write!(
                f,
                "max catch-up ticks must be in 1..={HARD_MAX_CATCHUP_TICKS}"
            ),
            Self::InvalidTickInterval => {
                write!(f, "invalid simulation tick interval or frame delta ceiling")
            }
            Self::NonMonotonicTimestamp => {
                write!(f, "timestamp must be monotonically non-decreasing")
            }
            Self::NonFiniteInput => write!(f, "floating-point input contains NaN or Infinity"),
            Self::ValueOutOfBounds => write!(f, "input value is outside valid bounds"),
            Self::InvalidDeadzone => write!(
                f,
                "deadzone must be in [0.0, {MAX_DEADZONE}] and sensitivity curve in [0.0, 1.0]"
            ),
            Self::InvalidButtonSlot => write!(f, "button slot must be < {BUTTON_SLOT_COUNT}"),
            Self::InvalidAxisSlot => write!(f, "axis slot must be < {AXIS_SLOT_COUNT}"),
            Self::TooManyChanges => write!(f, "input batch exceeded {MAX_CHANGES} action changes"),
            Self::TooManyBindings => write!(f, "scancode binding table full ({MAX_KEY_BINDINGS})"),
            Self::BufferTooSmall => write!(f, "caller buffer or recorder capacity is too small"),
            Self::StreamFull => write!(f, "input stream frame count exceeds {MAX_STREAM_FRAMES}"),
            Self::StreamCorrupt => write!(f, "corrupted or malformed WCIS input stream"),
            Self::ArithmeticOverflow => write!(f, "checked integer arithmetic overflow"),
            Self::ClockFailure => write!(f, "underlying game-clock failure"),
        }
    }
}

impl std::error::Error for CadenceInputError {}

// ---------------------------------------------------------------------------
// Warrant-Aligned Scalar Contract Validators
// ---------------------------------------------------------------------------

/// Validate a display refresh rate in Hz against `1..=1000`.
///
/// Mirrors `validate_refresh_hz` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_refresh_hz(hz: u16) -> Result<bool, CadenceInputError> {
    if hz >= MIN_REFRESH_HZ && hz <= MAX_REFRESH_HZ {
        Ok(true)
    } else {
        Err(CadenceInputError::InvalidRefreshRate)
    }
}

/// Validate a bounded catch-up tick limit against `1..=1024`.
///
/// Mirrors `validate_max_catchup_ticks` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_max_catchup_ticks(ticks: u32) -> Result<bool, CadenceInputError> {
    if ticks >= 1 && ticks <= HARD_MAX_CATCHUP_TICKS {
        Ok(true)
    } else {
        Err(CadenceInputError::InvalidMaxCatchupTicks)
    }
}

/// Validate an integer deadzone in thousandths against `0..=950` (`[0.0, 0.95]`).
///
/// Mirrors `validate_deadzone_milli` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_deadzone_milli(dz_milli: u16) -> Result<bool, CadenceInputError> {
    if dz_milli <= 950 {
        Ok(true)
    } else {
        Err(CadenceInputError::InvalidDeadzone)
    }
}

/// Validate an input stream frame count against `MAX_STREAM_FRAMES` (`65_536`).
///
/// Mirrors `validate_stream_frame_count` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_stream_frame_count(frame_count: usize) -> Result<bool, CadenceInputError> {
    if frame_count <= MAX_STREAM_FRAMES {
        Ok(true)
    } else {
        Err(CadenceInputError::StreamFull)
    }
}

/// Validate exact `WCIS` v1 binary stream byte length `64 + frame_count * 80`.
///
/// Mirrors `validate_stream_blob_bytes` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_stream_blob_bytes(
    blob_bytes: usize,
    frame_count: usize,
) -> Result<bool, CadenceInputError> {
    if frame_count > MAX_STREAM_FRAMES {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let framing_bytes = STREAM_HEADER_BYTES + STREAM_TRAILER_BYTES;
    let Some(frames_bytes) = frame_count.checked_mul(STREAM_FRAME_BYTES) else {
        return Err(CadenceInputError::StreamCorrupt);
    };
    let Some(expected) = framing_bytes.checked_add(frames_bytes) else {
        return Err(CadenceInputError::StreamCorrupt);
    };
    if blob_bytes == expected {
        Ok(true)
    } else {
        Err(CadenceInputError::StreamCorrupt)
    }
}

/// Validate a symmetric quantized axis value against `-32767..=32767`.
///
/// Mirrors `validate_axis_sym` in `code/specs/window-cadence-input.warrant`.
pub const fn validate_axis_sym(axis_val: i32) -> Result<bool, CadenceInputError> {
    if axis_val >= -32767 && axis_val <= 32767 {
        Ok(true)
    } else {
        Err(CadenceInputError::ValueOutOfBounds)
    }
}

// ---------------------------------------------------------------------------
// 1. High-Frequency Frame Cadence (`CadenceScheduler`)
// ---------------------------------------------------------------------------

/// Supported display presentation refresh rates (`UI11b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshRate {
    /// Standard 60 Hz display refresh (`16_666_666` ns interval).
    Hz60,
    /// High-refresh 120 Hz display refresh (`8_333_333` ns interval).
    Hz120,
    /// Competitive 240 Hz display refresh (`4_166_666` ns interval).
    Hz240,
    /// Custom display refresh rate in Hz, validated to `1..=1000` Hz (e.g., `144` Hz).
    CustomHz(u16),
}

impl RefreshRate {
    /// Return the nominal integer frequency in Hz.
    #[inline]
    pub const fn refresh_hz(self) -> u16 {
        match self {
            Self::Hz60 => 60,
            Self::Hz120 => 120,
            Self::Hz240 => 240,
            Self::CustomHz(hz) => hz,
        }
    }

    /// Validate that this refresh rate lies in `1..=1000` Hz.
    #[inline]
    pub const fn refresh_validate(self) -> Result<u16, CadenceInputError> {
        let hz = self.refresh_hz();
        match validate_refresh_hz(hz) {
            Ok(_) => Ok(hz),
            Err(e) => Err(e),
        }
    }

    /// Compute the exact integer nanosecond presentation interval `1_000_000_000 / hz`.
    #[inline]
    pub const fn refresh_interval_ns(self) -> Result<u64, CadenceInputError> {
        match self.refresh_validate() {
            Ok(hz) => Ok(NS_PER_SECOND / (hz as u64)),
            Err(e) => Err(e),
        }
    }

    #[inline]
    pub(crate) const fn refresh_kind_u8(self) -> u8 {
        match self {
            Self::Hz60 => 0,
            Self::Hz120 => 1,
            Self::Hz240 => 2,
            Self::CustomHz(_) => 3,
        }
    }

    #[inline]
    pub(crate) const fn refresh_from_wire(kind: u8, hz: u16) -> Result<Self, CadenceInputError> {
        match kind {
            0 if hz == 60 => Ok(Self::Hz60),
            1 if hz == 120 => Ok(Self::Hz120),
            2 if hz == 240 => Ok(Self::Hz240),
            3 if hz >= MIN_REFRESH_HZ && hz <= MAX_REFRESH_HZ => Ok(Self::CustomHz(hz)),
            _ => Err(CadenceInputError::StreamCorrupt),
        }
    }
}

/// Configuration for [`CadenceScheduler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CadenceConfig {
    /// Display refresh cadence (`Hz60`, `Hz120`, `Hz240`, or `CustomHz(1..=1000)`).
    pub refresh_rate: RefreshRate,
    /// Fixed deterministic simulation timestep in integer nanoseconds.
    pub tick_ns: u64,
    /// Bounded catch-up tick ceiling per step (`1..=1024`, spiral-of-death guard).
    pub max_catchup_ticks: u32,
    /// Maximum wall-clock delta admitted into the accumulator per step (`>= tick_ns`).
    pub max_frame_delta_ns: u64,
    /// Vsync phase-lock snap tolerance in nanoseconds (`<= frame_interval_ns / 2`).
    pub vsync_phase_lock_ns: u64,
}

impl CadenceConfig {
    /// Construct and validate a custom [`CadenceConfig`].
    pub fn cadence_config_new(
        refresh_rate: RefreshRate,
        tick_ns: u64,
        max_catchup_ticks: u32,
        max_frame_delta_ns: u64,
        vsync_phase_lock_ns: u64,
    ) -> Result<Self, CadenceInputError> {
        let cfg = Self {
            refresh_rate,
            tick_ns,
            max_catchup_ticks,
            max_frame_delta_ns,
            vsync_phase_lock_ns,
        };
        cfg.cadence_config_validate()?;
        Ok(cfg)
    }

    /// Construct a matched-rate configuration where simulation `tick_ns` equals
    /// the display `refresh_interval_ns` (and phase-lock tolerance is clamped to
    /// `min(DEFAULT_VSYNC_PHASE_LOCK_NS, frame_interval_ns / 2)`).
    pub fn cadence_config_from_refresh(
        refresh_rate: RefreshRate,
    ) -> Result<Self, CadenceInputError> {
        let interval = refresh_rate.refresh_interval_ns()?;
        let max_delta = if DEFAULT_MAX_FRAME_DELTA_NS < interval {
            interval
        } else {
            DEFAULT_MAX_FRAME_DELTA_NS
        };
        let half_interval = interval / 2;
        let phase_lock = if DEFAULT_VSYNC_PHASE_LOCK_NS > half_interval {
            half_interval
        } else {
            DEFAULT_VSYNC_PHASE_LOCK_NS
        };
        Self::cadence_config_new(
            refresh_rate,
            interval,
            DEFAULT_MAX_CATCHUP_TICKS,
            max_delta,
            phase_lock,
        )
    }

    /// Validate every configuration field and relationship.
    pub fn cadence_config_validate(&self) -> Result<(), CadenceInputError> {
        let frame_interval_ns = self.refresh_rate.refresh_interval_ns()?;
        let _ = validate_max_catchup_ticks(self.max_catchup_ticks)?;
        if self.tick_ns == 0 || self.tick_ns > HARD_MAX_DELTA_NS {
            return Err(CadenceInputError::InvalidTickInterval);
        }
        if self.max_frame_delta_ns < self.tick_ns || self.max_frame_delta_ns > HARD_MAX_DELTA_NS {
            return Err(CadenceInputError::InvalidTickInterval);
        }
        if self.vsync_phase_lock_ns > frame_interval_ns / 2 {
            return Err(CadenceInputError::InvalidTickInterval);
        }
        Ok(())
    }

    /// Return the nominal frame interval `1_000_000_000 / hz` in integer nanoseconds.
    #[inline]
    pub const fn cadence_frame_interval_ns(&self) -> Result<u64, CadenceInputError> {
        self.refresh_rate.refresh_interval_ns()
    }
}

/// Cumulative frame-pacing and jitter telemetry reported by [`CadenceScheduler`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FramePacingStats {
    /// Total presentation frames paced by the scheduler.
    pub rendered_frames: u64,
    /// Total fixed simulation ticks executed across all frames.
    pub sim_ticks: u64,
    /// Total missed display refresh intervals detected from frame spikes.
    pub dropped_frames: u64,
    /// Most recent frame's absolute timing deviation from `frame_interval_ns`.
    pub jitter_ns: u64,
    /// Peak observed frame jitter in nanoseconds.
    pub max_jitter_ns: u64,
    /// Cumulative wall nanoseconds discarded by delta-cap or spiral-of-death guards.
    pub total_dropped_ns: u64,
    /// Number of steps where `game-clock`'s spiral-of-death clamp fired.
    pub spiral_clamped_frames: u64,
}

/// Output produced by one step of [`CadenceScheduler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CadenceStepOutput {
    /// Number of deterministic simulation ticks to execute (`0..=max_catchup_ticks`).
    pub sim_ticks_to_run: u32,
    /// Whether this cadence step crossed a display presentation interval.
    pub should_present: bool,
    /// Sub-tick render interpolation factor in thousandths (`0..1000`).
    pub alpha_milli: u32,
    /// Sub-tick render interpolation factor in Q16.16 fixed point (`0..65536`).
    pub alpha_q16: u32,
    /// Raw elapsed nanoseconds since the previous cadence step.
    pub raw_delta_ns: u64,
    /// Effective delta passed into `game-clock` after vsync phase-lock snapping.
    pub effective_delta_ns: u64,
    /// Absolute timing jitter relative to one nominal `frame_interval_ns`.
    pub jitter_ns: u64,
    /// Missed display refresh intervals on this step (`0` when on cadence).
    pub dropped_frames: u64,
    /// Whether the spiral-of-death catch-up cap fired on this step.
    pub spiral_clamped: bool,
    /// Snapshot of cumulative pacing telemetry after this step.
    pub stats: FramePacingStats,
}

/// Pure deterministic high-frequency frame cadence scheduler (`UI11b`).
///
/// Wraps [`GameClockState`] (`GAME10`) with vsync phase-locking, monotonic
/// caller-supplied `now_ns: u64` tracking, bounded catch-up, and pacing
/// telemetry (`FramePacingStats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CadenceScheduler {
    config: CadenceConfig,
    clock: GameClockState,
    initialized: bool,
    last_timestamp_ns: u64,
    phase_budget_ns: u64,
    stats: FramePacingStats,
}

impl CadenceScheduler {
    /// Construct a [`CadenceScheduler`] for a standard or custom [`RefreshRate`].
    pub fn scheduler_new(refresh_rate: RefreshRate) -> Result<Self, CadenceInputError> {
        let config = CadenceConfig::cadence_config_from_refresh(refresh_rate)?;
        Self::scheduler_from_config(config)
    }

    /// Construct a [`CadenceScheduler`] from an explicit validated [`CadenceConfig`].
    pub fn scheduler_from_config(config: CadenceConfig) -> Result<Self, CadenceInputError> {
        config.cadence_config_validate()?;
        let clock_cfg = GameClockConfig::new(
            config.tick_ns,
            config.max_catchup_ticks,
            config.max_frame_delta_ns,
        )
        .map_err(|_| CadenceInputError::InvalidTickInterval)?;
        let clock = new_clock(clock_cfg).map_err(|_| CadenceInputError::ClockFailure)?;
        Ok(Self {
            config,
            clock,
            initialized: false,
            last_timestamp_ns: 0,
            phase_budget_ns: 0,
            stats: FramePacingStats::default(),
        })
    }

    /// Validate internal scheduler invariants (`config`, `clock`, `phase_budget_ns`).
    pub fn scheduler_validate(&self) -> Result<(), CadenceInputError> {
        self.config.cadence_config_validate()?;
        validate_state(&self.clock).map_err(|_| CadenceInputError::ClockFailure)?;
        if self.clock.fixed_dt_ns != self.config.tick_ns
            || self.clock.max_frame_steps != self.config.max_catchup_ticks
            || self.clock.max_frame_delta_ns != self.config.max_frame_delta_ns
        {
            return Err(CadenceInputError::ClockFailure);
        }
        let interval = self.config.cadence_frame_interval_ns()?;
        if self.phase_budget_ns >= interval {
            return Err(CadenceInputError::InvalidTickInterval);
        }
        Ok(())
    }

    /// Advance the scheduler using a caller-supplied monotonic timestamp `now_ns`.
    ///
    /// * First call anchors `last_timestamp_ns = now_ns` and presents the initial
    ///   frame (`sim_ticks_to_run = 0`, `should_present = true`).
    /// * Subsequent calls reject `now_ns < last_timestamp_ns` with
    ///   [`CadenceInputError::NonMonotonicTimestamp`] without mutating `self`.
    /// * Near-vsync jitter within `vsync_phase_lock_ns` snaps `effective_delta_ns`
    ///   to an exact frame-interval multiple for clean 1:1 lock.
    pub fn scheduler_step(&mut self, now_ns: u64) -> Result<CadenceStepOutput, CadenceInputError> {
        self.scheduler_validate()?;
        if !self.initialized {
            let next_rendered = self
                .stats
                .rendered_frames
                .checked_add(1)
                .ok_or(CadenceInputError::ArithmeticOverflow)?;
            let mut next_stats = self.stats;
            next_stats.rendered_frames = next_rendered;
            self.initialized = true;
            self.last_timestamp_ns = now_ns;
            self.stats = next_stats;
            return Ok(CadenceStepOutput {
                sim_ticks_to_run: 0,
                should_present: true,
                alpha_milli: 0,
                alpha_q16: 0,
                raw_delta_ns: 0,
                effective_delta_ns: 0,
                jitter_ns: 0,
                dropped_frames: 0,
                spiral_clamped: false,
                stats: next_stats,
            });
        }
        if now_ns < self.last_timestamp_ns {
            return Err(CadenceInputError::NonMonotonicTimestamp);
        }
        let raw_delta_ns = now_ns - self.last_timestamp_ns;
        self.step_with_delta_internal(raw_delta_ns, Some(now_ns))
    }

    /// Advance the scheduler by an explicit elapsed nanosecond delta `raw_delta_ns`.
    ///
    /// Useful for headless deterministic tests and fixed-step replays without
    /// constructing synthetic monotonic timestamps. Atomic on `Err`.
    pub fn scheduler_advance_delta(
        &mut self,
        raw_delta_ns: u64,
    ) -> Result<CadenceStepOutput, CadenceInputError> {
        self.scheduler_validate()?;
        let next_ts = if self.initialized {
            Some(
                self.last_timestamp_ns
                    .checked_add(raw_delta_ns)
                    .ok_or(CadenceInputError::ArithmeticOverflow)?,
            )
        } else {
            None
        };
        self.step_with_delta_internal(raw_delta_ns, next_ts)
    }

    fn step_with_delta_internal(
        &mut self,
        raw_delta_ns: u64,
        next_ts: Option<u64>,
    ) -> Result<CadenceStepOutput, CadenceInputError> {
        let interval = self.config.cadence_frame_interval_ns()?;
        let phase_lock = self.config.vsync_phase_lock_ns;

        let jitter_ns = if raw_delta_ns == 0 {
            0
        } else {
            raw_delta_ns.abs_diff(interval)
        };

        // Vsync phase-lock: snap deltas within `±vsync_phase_lock_ns` of a positive
        // integer multiple of `interval` so OS scheduling micro-jitter does not
        // cause spurious 0-step/2-step oscillation.
        let effective_delta_ns =
            if phase_lock > 0 && raw_delta_ns >= interval.saturating_sub(phase_lock) {
                let rem = raw_delta_ns % interval;
                if rem <= phase_lock && raw_delta_ns >= interval {
                    raw_delta_ns - rem
                } else if interval - rem <= phase_lock {
                    raw_delta_ns.saturating_add(interval - rem)
                } else {
                    raw_delta_ns
                }
            } else {
                raw_delta_ns
            };

        // Step the underlying GAME10 deterministic accumulator.
        let clock_res = advance_frame(&self.clock, effective_delta_ns)
            .map_err(|_| CadenceInputError::ClockFailure)?;

        // Track presentation phase budget without overflowing `u64`.
        let budget_add = if effective_delta_ns > self.config.max_frame_delta_ns {
            self.config.max_frame_delta_ns
        } else {
            effective_delta_ns
        };
        let total_phase = self
            .phase_budget_ns
            .checked_add(budget_add)
            .ok_or(CadenceInputError::ArithmeticOverflow)?;
        let frames_crossed = total_phase / interval;
        let next_phase_budget = total_phase % interval;
        let should_present = frames_crossed >= 1;

        let raw_intervals = raw_delta_ns / interval;
        let dropped_frames_step =
            if raw_delta_ns > interval.saturating_add(phase_lock) && raw_intervals >= 2 {
                raw_intervals - 1
            } else {
                0
            };

        let next_rendered = self
            .stats
            .rendered_frames
            .checked_add(u64::from(should_present))
            .ok_or(CadenceInputError::ArithmeticOverflow)?;
        let next_sim_ticks = self
            .stats
            .sim_ticks
            .checked_add(u64::from(clock_res.steps_to_run))
            .ok_or(CadenceInputError::ArithmeticOverflow)?;
        let next_dropped_frames = self
            .stats
            .dropped_frames
            .checked_add(dropped_frames_step)
            .ok_or(CadenceInputError::ArithmeticOverflow)?;
        let next_max_jitter = if jitter_ns > self.stats.max_jitter_ns {
            jitter_ns
        } else {
            self.stats.max_jitter_ns
        };

        let next_stats = FramePacingStats {
            rendered_frames: next_rendered,
            sim_ticks: next_sim_ticks,
            dropped_frames: next_dropped_frames,
            jitter_ns,
            max_jitter_ns: next_max_jitter,
            total_dropped_ns: clock_res.state.total_dropped_ns,
            spiral_clamped_frames: clock_res.state.spiral_clamped_frames,
        };

        // Commit atomically only after all checked arithmetic succeeded.
        self.clock = clock_res.state;
        self.phase_budget_ns = next_phase_budget;
        self.stats = next_stats;
        if let Some(ts) = next_ts {
            self.last_timestamp_ns = ts;
            self.initialized = true;
        }

        Ok(CadenceStepOutput {
            sim_ticks_to_run: clock_res.steps_to_run,
            should_present,
            alpha_milli: clock_res.alpha_milli,
            alpha_q16: clock_res.alpha_q16,
            raw_delta_ns,
            effective_delta_ns,
            jitter_ns,
            dropped_frames: dropped_frames_step,
            spiral_clamped: clock_res.spiral_of_death_clamped,
            stats: next_stats,
        })
    }

    /// Dynamically switch the display refresh rate while preserving accumulator state.
    ///
    /// Atomic on `Err`.
    pub fn scheduler_set_refresh(
        &mut self,
        refresh_rate: RefreshRate,
    ) -> Result<(), CadenceInputError> {
        let interval = refresh_rate.refresh_interval_ns()?;
        let mut next_cfg = self.config;
        next_cfg.refresh_rate = refresh_rate;
        let half = interval / 2;
        if next_cfg.vsync_phase_lock_ns > half {
            next_cfg.vsync_phase_lock_ns = half;
        }
        next_cfg.cadence_config_validate()?;
        self.config = next_cfg;
        self.phase_budget_ns %= interval;
        Ok(())
    }

    /// Reset accumulator, timestamp anchor, and telemetry while retaining config.
    pub fn scheduler_reset(&mut self) -> Result<(), CadenceInputError> {
        let fresh = Self::scheduler_from_config(self.config)?;
        *self = fresh;
        Ok(())
    }

    /// Borrow the active [`CadenceConfig`].
    #[inline]
    pub const fn scheduler_config(&self) -> &CadenceConfig {
        &self.config
    }

    /// Borrow the underlying `game-clock` [`GameClockState`].
    #[inline]
    pub const fn scheduler_clock_state(&self) -> &GameClockState {
        &self.clock
    }

    /// Return a copy of current [`FramePacingStats`].
    #[inline]
    pub const fn scheduler_stats(&self) -> FramePacingStats {
        self.stats
    }

    /// Return the most recent monotonic timestamp passed to `scheduler_step`, if any.
    #[inline]
    pub const fn scheduler_last_timestamp_ns(&self) -> Option<u64> {
        if self.initialized {
            Some(self.last_timestamp_ns)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Sub-Millisecond Input Polling & Gamepad Normalization
// ---------------------------------------------------------------------------

/// Analogue deadzone and cubic response curve configuration.
///
/// Both `radial_deadzone` and `axial_deadzone` are strictly bounded to `[0.0, 0.95]`
/// so the normalization denominator `1.0 - deadzone >= 0.05` never divides by zero
/// (`CWE-369`). `sensitivity_curve` is bounded to `[0.0, 1.0]`, blending linearly
/// (`0.0`) to cubic (`1.0`) via `(1.0 - c) * t + c * t^3` with zero `libm` calls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeadzoneConfig {
    /// Radial deadzone radius in `[0.0, 0.95]` for 2D thumbsticks.
    pub radial_deadzone: f64,
    /// Per-axis deadzone threshold in `[0.0, 0.95]`.
    pub axial_deadzone: f64,
    /// Response curve blend in `[0.0, 1.0]` (`0.0` = linear, `1.0` = cubic).
    pub sensitivity_curve: f64,
}

impl DeadzoneConfig {
    /// Return default gamepad deadzone settings (`radial=0.15, axial=0.05, curve=0.35`).
    #[inline]
    pub const fn deadzone_default() -> Self {
        Self {
            radial_deadzone: DEFAULT_RADIAL_DEADZONE,
            axial_deadzone: DEFAULT_AXIAL_DEADZONE,
            sensitivity_curve: DEFAULT_SENSITIVITY_CURVE,
        }
    }

    /// Construct and validate a [`DeadzoneConfig`].
    pub fn deadzone_new(
        radial_deadzone: f64,
        axial_deadzone: f64,
        sensitivity_curve: f64,
    ) -> Result<Self, CadenceInputError> {
        let radial = check_deadzone_scalar(radial_deadzone)?;
        let axial = check_deadzone_scalar(axial_deadzone)?;
        let curve = check_curve_scalar(sensitivity_curve)?;
        Ok(Self {
            radial_deadzone: radial,
            axial_deadzone: axial,
            sensitivity_curve: curve,
        })
    }

    /// Validate all deadzone and sensitivity curve bounds.
    pub fn deadzone_validate(&self) -> Result<(), CadenceInputError> {
        let _ = check_deadzone_scalar(self.radial_deadzone)?;
        let _ = check_deadzone_scalar(self.axial_deadzone)?;
        let _ = check_curve_scalar(self.sensitivity_curve)?;
        Ok(())
    }

    /// Normalize a single 1D analogue axis `value in [-1.0, 1.0]` through axial
    /// deadzone and sensitivity curve.
    pub fn deadzone_apply_axis(&self, value: f64) -> Result<f64, CadenceInputError> {
        self.deadzone_validate()?;
        let v = check_range(value, -1.0, 1.0)?;
        let mag = abs_f64(v);
        if mag <= self.axial_deadzone {
            return Ok(0.0);
        }
        let denom = 1.0 - self.axial_deadzone;
        let t = ((mag - self.axial_deadzone) / denom).clamp(0.0, 1.0);
        let curved = (1.0 - self.sensitivity_curve) * t + self.sensitivity_curve * t * t * t;
        let signed = if v < 0.0 { -curved } else { curved };
        Ok(canon_zero(signed.clamp(-1.0, 1.0)))
    }

    /// Normalize a 2D thumbstick `(x, y)` in `[-1.0, 1.0]^2` through axial deadzone,
    /// radial deadzone, unit-circle clamping, and sensitivity curve with zero `libm`.
    pub fn deadzone_apply_stick(&self, x: f64, y: f64) -> Result<(f64, f64), CadenceInputError> {
        self.deadzone_validate()?;
        let vx = check_range(x, -1.0, 1.0)?;
        let vy = check_range(y, -1.0, 1.0)?;

        let ax_denom = 1.0 - self.axial_deadzone;
        let ax = if abs_f64(vx) <= self.axial_deadzone {
            0.0
        } else {
            let scaled = (abs_f64(vx) - self.axial_deadzone) / ax_denom;
            if vx < 0.0 {
                -scaled
            } else {
                scaled
            }
        };
        let ay = if abs_f64(vy) <= self.axial_deadzone {
            0.0
        } else {
            let scaled = (abs_f64(vy) - self.axial_deadzone) / ax_denom;
            if vy < 0.0 {
                -scaled
            } else {
                scaled
            }
        };

        let mag = pure_sqrt_f64(ax * ax + ay * ay)?;
        if mag <= self.radial_deadzone || mag == 0.0 {
            return Ok((0.0, 0.0));
        }

        let clamped_mag = if mag > 1.0 { 1.0 } else { mag };
        let rad_denom = 1.0 - self.radial_deadzone;
        let t = ((clamped_mag - self.radial_deadzone) / rad_denom).clamp(0.0, 1.0);
        let curved = (1.0 - self.sensitivity_curve) * t + self.sensitivity_curve * t * t * t;

        let nx = canon_zero(((ax / mag) * curved).clamp(-1.0, 1.0));
        let ny = canon_zero(((ay / mag) * curved).clamp(-1.0, 1.0));
        Ok((nx, ny))
    }
}

impl Default for DeadzoneConfig {
    #[inline]
    fn default() -> Self {
        Self::deadzone_default()
    }
}

/// Keyboard state sample captured at sub-millisecond resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardSample {
    /// Platform-independent hardware scancode.
    pub scancode: u32,
    /// Press or release transition state from `window-core`.
    pub state: ElementState,
    /// Active keyboard modifier keys.
    pub modifiers: ModifiersState,
}

/// Pointer position, sub-pixel relative motion delta, and button mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    /// Logical X pointer position in `[-MAX_POINTER_COORD, MAX_POINTER_COORD]`.
    pub pos_x: f64,
    /// Logical Y pointer position in `[-MAX_POINTER_COORD, MAX_POINTER_COORD]`.
    pub pos_y: f64,
    /// Sub-frame relative X motion delta.
    pub delta_x: f64,
    /// Sub-frame relative Y motion delta.
    pub delta_y: f64,
    /// Bitmask of held pointer buttons (mapped to action slots `32..48`).
    pub buttons_mask: u16,
}

/// Raw gamepad analogue axis representation (`i16` HID counts or `f64` normalized units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GamepadAxisInput {
    /// Signed 16-bit hardware HID axes (`i16::MIN` safely maps to `-1.0`).
    I16 {
        /// Left stick horizontal axis.
        left_x: i16,
        /// Left stick vertical axis.
        left_y: i16,
        /// Right stick horizontal axis.
        right_x: i16,
        /// Right stick vertical axis.
        right_y: i16,
        /// Left analogue trigger.
        left_trigger: i16,
        /// Right analogue trigger.
        right_trigger: i16,
    },
    /// Normalized floating-point axes in `[-1.0, 1.0]`.
    F64 {
        /// Left stick horizontal axis in `[-1.0, 1.0]`.
        left_x: f64,
        /// Left stick vertical axis in `[-1.0, 1.0]`.
        left_y: f64,
        /// Right stick horizontal axis in `[-1.0, 1.0]`.
        right_x: f64,
        /// Right stick vertical axis in `[-1.0, 1.0]`.
        right_y: f64,
        /// Left analogue trigger in `[-1.0, 1.0]`.
        left_trigger: f64,
        /// Right analogue trigger in `[-1.0, 1.0]`.
        right_trigger: f64,
    },
}

/// Gamepad poll snapshot with connection flag, 32-bit button mask, and dual-stick/trigger axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadSample {
    /// Zero-based controller index on the host.
    pub gamepad_index: u8,
    /// Whether the gamepad is currently connected (`false` releases held pad buttons & zeroes axes).
    pub connected: bool,
    /// 32-bit digital button bitmask (mapped to action slots `0..32`).
    pub buttons_mask: u32,
    /// Analogue dual-stick and trigger axes.
    pub axes: GamepadAxisInput,
}

/// Device-specific payload inside [`RawInputSample`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RawInputPayload {
    /// Keyboard scancode press/release sample.
    Keyboard(KeyboardSample),
    /// Pointer position, delta, and button sample.
    Pointer(PointerSample),
    /// Gamepad buttons and analogue sticks/triggers sample.
    Gamepad(GamepadSample),
}

/// Timestamped raw device sample polled at sub-millisecond cadence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawInputSample {
    /// Caller-supplied monotonic event timestamp in nanoseconds.
    pub event_ns: u64,
    /// Zero-based player index (`u16`).
    pub player: u16,
    /// Device payload.
    pub payload: RawInputPayload,
}

impl RawInputSample {
    /// Construct a keyboard [`RawInputSample`].
    #[inline]
    pub const fn sample_keyboard(
        event_ns: u64,
        player: u16,
        scancode: u32,
        state: ElementState,
        modifiers: ModifiersState,
    ) -> Self {
        Self {
            event_ns,
            player,
            payload: RawInputPayload::Keyboard(KeyboardSample {
                scancode,
                state,
                modifiers,
            }),
        }
    }

    /// Construct a pointer [`RawInputSample`].
    #[inline]
    pub const fn sample_pointer(
        event_ns: u64,
        player: u16,
        pos_x: f64,
        pos_y: f64,
        delta_x: f64,
        delta_y: f64,
        buttons_mask: u16,
    ) -> Self {
        Self {
            event_ns,
            player,
            payload: RawInputPayload::Pointer(PointerSample {
                pos_x,
                pos_y,
                delta_x,
                delta_y,
                buttons_mask,
            }),
        }
    }

    /// Construct a gamepad [`RawInputSample`].
    #[inline]
    pub const fn sample_gamepad(
        event_ns: u64,
        player: u16,
        gamepad_index: u8,
        connected: bool,
        buttons_mask: u32,
        axes: GamepadAxisInput,
    ) -> Self {
        Self {
            event_ns,
            player,
            payload: RawInputPayload::Gamepad(GamepadSample {
                gamepad_index,
                connected,
                buttons_mask,
                axes,
            }),
        }
    }

    /// Validate finite scalar and range invariants of this sample without mutating anything.
    pub fn sample_validate(&self) -> Result<(), CadenceInputError> {
        match self.payload {
            RawInputPayload::Keyboard(_) => Ok(()),
            RawInputPayload::Pointer(p) => {
                let _ = check_pointer_scalar(p.pos_x)?;
                let _ = check_pointer_scalar(p.pos_y)?;
                let _ = check_pointer_scalar(p.delta_x)?;
                let _ = check_pointer_scalar(p.delta_y)?;
                Ok(())
            }
            RawInputPayload::Gamepad(g) => match g.axes {
                GamepadAxisInput::I16 { .. } => Ok(()),
                GamepadAxisInput::F64 {
                    left_x,
                    left_y,
                    right_x,
                    right_y,
                    left_trigger,
                    right_trigger,
                } => {
                    let _ = check_range(left_x, -1.0, 1.0)?;
                    let _ = check_range(left_y, -1.0, 1.0)?;
                    let _ = check_range(right_x, -1.0, 1.0)?;
                    let _ = check_range(right_y, -1.0, 1.0)?;
                    let _ = check_range(left_trigger, -1.0, 1.0)?;
                    let _ = check_range(right_trigger, -1.0, 1.0)?;
                    Ok(())
                }
            },
        }
    }
}

/// Normalized, quantized, `Copy`-friendly input frame aligned with `game_input_frame::ActionFrame`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameInputFrame {
    /// Player slot index (`u16`).
    pub player: u16,
    /// Caller-assigned deterministic simulation tick.
    pub tick: u64,
    /// Latest monotonic event timestamp represented by this frame in nanoseconds.
    pub event_ns: u64,
    /// 64-bit held button mask after applying the frame's changes.
    pub held_buttons: ActionMask,
    /// 64-bit rising-edge pressed button mask for this frame.
    pub pressed_buttons: ActionMask,
    /// 64-bit falling-edge released button mask for this frame.
    pub released_buttons: ActionMask,
    /// 16 symmetric quantized axis levels (`-32767..=32767`).
    pub axes: AxisArray,
}

impl GameInputFrame {
    /// Convert a `game_input_frame::ActionFrame` into a [`GameInputFrame`].
    pub fn game_frame_from_action(
        frame: &ActionFrame,
        player: u16,
        event_ns: u64,
    ) -> Result<Self, CadenceInputError> {
        if frame.player_id.get() != u32::from(player) {
            return Err(CadenceInputError::ValueOutOfBounds);
        }
        let out = Self {
            player,
            tick: frame.tick,
            event_ns,
            held_buttons: frame.held_buttons,
            pressed_buttons: frame.pressed_buttons,
            released_buttons: frame.released_buttons,
            axes: frame.axes,
        };
        out.game_frame_validate()?;
        Ok(out)
    }

    /// Convert this [`GameInputFrame`] into a `game_input_frame::ActionFrame`.
    #[inline]
    pub const fn game_frame_to_action(&self) -> ActionFrame {
        ActionFrame {
            player_id: PlayerId::new(self.player as u32),
            tick: self.tick,
            held_buttons: self.held_buttons,
            pressed_buttons: self.pressed_buttons,
            released_buttons: self.released_buttons,
            axes: self.axes,
        }
    }

    /// Validate that all 16 quantized axes respect the symmetric `-32767..=32767` bound.
    pub fn game_frame_validate(&self) -> Result<(), CadenceInputError> {
        for &v in &self.axes {
            let _ = validate_axis_sym(i32::from(v))?;
        }
        Ok(())
    }
}

/// Scancode-to-action-slot mapping entry for [`InputNormalizer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBinding {
    /// Hardware scancode.
    pub scancode: u32,
    /// Target `game-input-frame` button slot (`0..64`).
    pub button_slot: u8,
}

/// Zero-allocation deterministic normalizer translating sub-ms [`RawInputSample`]
/// batches into [`GameInputFrame`] / [`ActionFrame`] via `game_input_frame::reduce_frame`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputNormalizer {
    player: u16,
    deadzone: DeadzoneConfig,
    state: InputState,
    pointer_pos_scale: f64,
    pointer_delta_scale: f64,
    last_event_ns: u64,
    has_events: bool,
    bindings: [KeyBinding; MAX_KEY_BINDINGS],
    binding_count: usize,
}

impl InputNormalizer {
    /// Create a new [`InputNormalizer`] for `player` with the given [`DeadzoneConfig`].
    pub fn normalizer_new(
        player: u16,
        deadzone: DeadzoneConfig,
    ) -> Result<Self, CadenceInputError> {
        deadzone.deadzone_validate()?;
        Ok(Self {
            player,
            deadzone,
            state: InputState {
                player_id: PlayerId::new(u32::from(player)),
                held_buttons: 0,
                axes: [0; AXIS_SLOT_COUNT],
            },
            pointer_pos_scale: DEFAULT_POINTER_POS_SCALE,
            pointer_delta_scale: DEFAULT_POINTER_DELTA_SCALE,
            last_event_ns: 0,
            has_events: false,
            bindings: [KeyBinding {
                scancode: 0,
                button_slot: 0,
            }; MAX_KEY_BINDINGS],
            binding_count: 0,
        })
    }

    /// Bind or update a keyboard `scancode` to a `button_slot` (`0..64`).
    ///
    /// Atomic on `Err`.
    pub fn normalizer_bind_scancode(
        &mut self,
        scancode: u32,
        button_slot: u8,
    ) -> Result<(), CadenceInputError> {
        if usize::from(button_slot) >= BUTTON_SLOT_COUNT {
            return Err(CadenceInputError::InvalidButtonSlot);
        }
        if let Some(existing) = self
            .bindings
            .get_mut(..self.binding_count)
            .and_then(|slice| slice.iter_mut().find(|b| b.scancode == scancode))
        {
            existing.button_slot = button_slot;
            return Ok(());
        }
        if self.binding_count >= MAX_KEY_BINDINGS {
            return Err(CadenceInputError::TooManyBindings);
        }
        let slot = self
            .bindings
            .get_mut(self.binding_count)
            .ok_or(CadenceInputError::TooManyBindings)?;
        *slot = KeyBinding {
            scancode,
            button_slot,
        };
        self.binding_count += 1;
        Ok(())
    }

    /// Configure positive finite pointer normalization divisors for position and delta axes.
    pub fn normalizer_set_pointer_scales(
        &mut self,
        pos_scale: f64,
        delta_scale: f64,
    ) -> Result<(), CadenceInputError> {
        let pos = check_range(pos_scale, 1.0, MAX_POINTER_SCALE)?;
        let delta = check_range(delta_scale, 1.0, MAX_POINTER_SCALE)?;
        self.pointer_pos_scale = pos;
        self.pointer_delta_scale = delta;
        Ok(())
    }

    /// Reset held buttons, axes, and timestamp tracking while retaining bindings and deadzone config.
    pub fn normalizer_reset(&mut self) -> Result<(), CadenceInputError> {
        self.deadzone.deadzone_validate()?;
        self.state.held_buttons = 0;
        self.state.axes.fill(0);
        self.last_event_ns = 0;
        self.has_events = false;
        Ok(())
    }

    /// Normalize a batch of sub-millisecond [`RawInputSample`]s into a [`GameInputFrame`]
    /// with zero heap allocations.
    ///
    /// Atomic on `Err`: validates `deadzone`, pointer scales, batch bounds,
    /// player matching, monotonic timestamps, scalar ranges, and `MAX_CHANGES`
    /// limit before mutating `self`.
    pub fn normalizer_process_batch(
        &mut self,
        tick: u64,
        samples: &[RawInputSample],
    ) -> Result<GameInputFrame, CadenceInputError> {
        self.deadzone.deadzone_validate()?;
        let _ = check_range(self.pointer_pos_scale, 1.0, MAX_POINTER_SCALE)?;
        let _ = check_range(self.pointer_delta_scale, 1.0, MAX_POINTER_SCALE)?;

        if samples.len() > MAX_SAMPLE_BATCH {
            return Err(CadenceInputError::TooManyChanges);
        }

        // Upfront validation of every sample before touching any state.
        let mut expected_min_ns = if self.has_events {
            self.last_event_ns
        } else {
            0
        };
        let mut seen_any = self.has_events;
        let mut final_event_ns = self.last_event_ns;

        for sample in samples {
            if sample.player != self.player {
                return Err(CadenceInputError::ValueOutOfBounds);
            }
            sample.sample_validate()?;
            if seen_any && sample.event_ns < expected_min_ns {
                return Err(CadenceInputError::NonMonotonicTimestamp);
            }
            expected_min_ns = sample.event_ns;
            final_event_ns = sample.event_ns;
            seen_any = true;
        }

        let mut changes = [ActionChange::Button {
            action_id: ButtonActionId::new(0),
            down: false,
        }; MAX_CHANGES];
        let mut change_count: usize = 0;
        let mut shadow_held = self.state.held_buttons;
        let mut shadow_axes = self.state.axes;

        for sample in samples {
            match sample.payload {
                RawInputPayload::Keyboard(kb) => {
                    if let Some(slot) = self.lookup_scancode(kb.scancode) {
                        let down = matches!(kb.state, ElementState::Pressed);
                        push_change(
                            &mut changes,
                            &mut change_count,
                            ActionChange::Button {
                                action_id: ButtonActionId::new(slot),
                                down,
                            },
                        )?;
                        let bit = 1_u64 << slot;
                        if down {
                            shadow_held |= bit;
                        } else {
                            shadow_held &= !bit;
                        }
                    }
                }
                RawInputPayload::Pointer(ptr) => {
                    // Map pointer buttons into slots 32..48.
                    let cur_ptr_mask = ((shadow_held >> 32) & 0xFFFF) as u16;
                    let diff = cur_ptr_mask ^ ptr.buttons_mask;
                    for bit_idx in 0..16_u8 {
                        if (diff & (1_u16 << bit_idx)) != 0 {
                            let slot = 32 + bit_idx;
                            let down = (ptr.buttons_mask & (1_u16 << bit_idx)) != 0;
                            push_change(
                                &mut changes,
                                &mut change_count,
                                ActionChange::Button {
                                    action_id: ButtonActionId::new(slot),
                                    down,
                                },
                            )?;
                            let mask = 1_u64 << slot;
                            if down {
                                shadow_held |= mask;
                            } else {
                                shadow_held &= !mask;
                            }
                        }
                    }
                    let qx = quantize_pointer_to_i16(ptr.pos_x, self.pointer_pos_scale)?;
                    let qy = quantize_pointer_to_i16(ptr.pos_y, self.pointer_pos_scale)?;
                    let qdx = quantize_pointer_to_i16(ptr.delta_x, self.pointer_delta_scale)?;
                    let qdy = quantize_pointer_to_i16(ptr.delta_y, self.pointer_delta_scale)?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_POINTER_POS_X,
                        qx,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_POINTER_POS_Y,
                        qy,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_POINTER_DELTA_X,
                        qdx,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_POINTER_DELTA_Y,
                        qdy,
                    )?;
                }
                RawInputPayload::Gamepad(gp) => {
                    let target_buttons = if gp.connected { gp.buttons_mask } else { 0 };
                    let cur_gp_mask = (shadow_held & 0xFFFF_FFFF) as u32;
                    let diff = cur_gp_mask ^ target_buttons;
                    for bit_idx in 0..32_u8 {
                        if (diff & (1_u32 << bit_idx)) != 0 {
                            let down = (target_buttons & (1_u32 << bit_idx)) != 0;
                            push_change(
                                &mut changes,
                                &mut change_count,
                                ActionChange::Button {
                                    action_id: ButtonActionId::new(bit_idx),
                                    down,
                                },
                            )?;
                            let mask = 1_u64 << bit_idx;
                            if down {
                                shadow_held |= mask;
                            } else {
                                shadow_held &= !mask;
                            }
                        }
                    }

                    let (qlx, qly, qrx, qry, qlt, qrt) = if gp.connected {
                        self.normalize_gamepad_axes(gp.axes)?
                    } else {
                        (0, 0, 0, 0, 0, 0)
                    };

                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_LEFT_X,
                        qlx,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_LEFT_Y,
                        qly,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_RIGHT_X,
                        qrx,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_RIGHT_Y,
                        qry,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_LEFT_TRIGGER,
                        qlt,
                    )?;
                    emit_axis_if_changed(
                        &mut changes,
                        &mut change_count,
                        &mut shadow_axes,
                        AXIS_GAMEPAD_RIGHT_TRIGGER,
                        qrt,
                    )?;
                }
            }
        }

        let action_frame =
            reduce_frame(&self.state, tick, &changes[..change_count]).map_err(map_frame_error)?;
        let game_frame =
            GameInputFrame::game_frame_from_action(&action_frame, self.player, final_event_ns)?;

        // Commit state only after reduction and validation succeeded.
        self.state.held_buttons = action_frame.held_buttons;
        self.state.axes = action_frame.axes;
        self.last_event_ns = final_event_ns;
        if seen_any {
            self.has_events = true;
        }
        Ok(game_frame)
    }

    /// Normalize a batch of [`RawInputSample`]s and return `game_input_frame::ActionFrame` directly.
    pub fn normalizer_reduce_to_action_frame(
        &mut self,
        tick: u64,
        samples: &[RawInputSample],
    ) -> Result<ActionFrame, CadenceInputError> {
        let gf = self.normalizer_process_batch(tick, samples)?;
        Ok(gf.game_frame_to_action())
    }

    /// Borrow the underlying persistent `game_input_frame::InputState`.
    #[inline]
    pub const fn normalizer_current_state(&self) -> &InputState {
        &self.state
    }

    /// Return the latest processed sample timestamp in nanoseconds, if any.
    #[inline]
    pub const fn normalizer_last_event_ns(&self) -> Option<u64> {
        if self.has_events {
            Some(self.last_event_ns)
        } else {
            None
        }
    }

    /// Return the configured `u16` player index.
    #[inline]
    pub const fn normalizer_player(&self) -> u16 {
        self.player
    }

    /// Return a copy of the active [`DeadzoneConfig`].
    #[inline]
    pub const fn normalizer_deadzone(&self) -> DeadzoneConfig {
        self.deadzone
    }

    fn lookup_scancode(&self, scancode: u32) -> Option<u8> {
        self.bindings
            .get(..self.binding_count)?
            .iter()
            .find(|b| b.scancode == scancode)
            .map(|b| b.button_slot)
    }

    fn normalize_gamepad_axes(
        &self,
        axes: GamepadAxisInput,
    ) -> Result<(i16, i16, i16, i16, i16, i16), CadenceInputError> {
        let (lx, ly, rx, ry, lt, rt) = match axes {
            GamepadAxisInput::I16 {
                left_x,
                left_y,
                right_x,
                right_y,
                left_trigger,
                right_trigger,
            } => (
                i16_to_unit_f64(left_x),
                i16_to_unit_f64(left_y),
                i16_to_unit_f64(right_x),
                i16_to_unit_f64(right_y),
                i16_to_unit_f64(left_trigger),
                i16_to_unit_f64(right_trigger),
            ),
            GamepadAxisInput::F64 {
                left_x,
                left_y,
                right_x,
                right_y,
                left_trigger,
                right_trigger,
            } => (
                left_x,
                left_y,
                right_x,
                right_y,
                left_trigger,
                right_trigger,
            ),
        };
        let (nlx, nly) = self.deadzone.deadzone_apply_stick(lx, ly)?;
        let (nrx, nry) = self.deadzone.deadzone_apply_stick(rx, ry)?;
        let nlt = self.deadzone.deadzone_apply_axis(lt)?;
        let nrt = self.deadzone.deadzone_apply_axis(rt)?;

        Ok((
            quantize_unit_to_i16(nlx)?,
            quantize_unit_to_i16(nly)?,
            quantize_unit_to_i16(nrx)?,
            quantize_unit_to_i16(nry)?,
            quantize_unit_to_i16(nlt)?,
            quantize_unit_to_i16(nrt)?,
        ))
    }
}

#[inline]
fn i16_to_unit_f64(v: i16) -> f64 {
    (f64::from(v) / 32767.0).clamp(-1.0, 1.0)
}

#[inline]
fn push_change(
    changes: &mut [ActionChange; MAX_CHANGES],
    count: &mut usize,
    change: ActionChange,
) -> Result<(), CadenceInputError> {
    if *count >= MAX_CHANGES {
        return Err(CadenceInputError::TooManyChanges);
    }
    let dst = changes
        .get_mut(*count)
        .ok_or(CadenceInputError::TooManyChanges)?;
    *dst = change;
    *count += 1;
    Ok(())
}

#[inline]
fn emit_axis_if_changed(
    changes: &mut [ActionChange; MAX_CHANGES],
    count: &mut usize,
    shadow_axes: &mut AxisArray,
    slot: u8,
    value: i16,
) -> Result<(), CadenceInputError> {
    let idx = usize::from(slot);
    let cur = shadow_axes
        .get(idx)
        .copied()
        .ok_or(CadenceInputError::InvalidAxisSlot)?;
    if cur != value {
        push_change(
            changes,
            count,
            ActionChange::Axis {
                action_id: AxisActionId::new(slot),
                value,
            },
        )?;
        if let Some(cell) = shadow_axes.get_mut(idx) {
            *cell = value;
        }
    }
    Ok(())
}

#[inline]
const fn map_frame_error(err: FrameError) -> CadenceInputError {
    match err {
        FrameError::TooManyChanges => CadenceInputError::TooManyChanges,
        FrameError::InvalidButtonActionId { .. } => CadenceInputError::InvalidButtonSlot,
        FrameError::InvalidAxisActionId { .. } => CadenceInputError::InvalidAxisSlot,
        FrameError::InvalidPreviousAxisValue { .. } | FrameError::InvalidAxisValue { .. } => {
            CadenceInputError::ValueOutOfBounds
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Deterministic Input Stream Recording & Binary Codec (`WCIS` v1)
// ---------------------------------------------------------------------------

/// Metadata header stored in [`InputStreamRecorder`] and serialized in `WCIS` v1 blobs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputStreamHeader {
    /// Binary stream format version ([`STREAM_VERSION`]).
    pub version: u32,
    /// Display refresh cadence used during capture.
    pub refresh_rate: RefreshRate,
    /// Catch-up tick cap configured on the scheduler (`1..=1024`).
    pub max_catchup_ticks: u32,
    /// Fixed simulation timestep in nanoseconds (`1..=HARD_MAX_DELTA_NS`).
    pub tick_ns: u64,
    /// Deadzone configuration active during input normalization.
    pub deadzone: DeadzoneConfig,
    /// Player slot recorded in this stream (`u16`).
    pub player: u16,
}

impl InputStreamHeader {
    /// Construct a validated [`InputStreamHeader`] from cadence and deadzone configurations.
    pub fn stream_header_new(
        cadence: &CadenceConfig,
        deadzone: DeadzoneConfig,
        player: u16,
    ) -> Result<Self, CadenceInputError> {
        cadence.cadence_config_validate()?;
        deadzone.deadzone_validate()?;
        Ok(Self {
            version: STREAM_VERSION,
            refresh_rate: cadence.refresh_rate,
            max_catchup_ticks: cadence.max_catchup_ticks,
            tick_ns: cadence.tick_ns,
            deadzone,
            player,
        })
    }

    /// Validate every field in this stream header.
    pub fn stream_header_validate(&self) -> Result<(), CadenceInputError> {
        if self.version != STREAM_VERSION {
            return Err(CadenceInputError::StreamCorrupt);
        }
        let _ = self.refresh_rate.refresh_validate()?;
        let _ = validate_max_catchup_ticks(self.max_catchup_ticks)?;
        if self.tick_ns == 0 || self.tick_ns > HARD_MAX_DELTA_NS {
            return Err(CadenceInputError::InvalidTickInterval);
        }
        self.deadzone.deadzone_validate()?;
        Ok(())
    }
}

/// One recorded frame entry inside [`InputStreamRecorder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputStreamFrame {
    /// Normalized [`GameInputFrame`] for this recorded step.
    pub frame: GameInputFrame,
    /// Number of simulation steps executed at this cadence step (`<= max_catchup_ticks`).
    pub sim_steps: u32,
    /// Whether this frame triggered display presentation.
    pub should_present: bool,
    /// Whether the spiral-of-death guard clamped catch-up ticks on this frame.
    pub spiral_clamped: bool,
}

impl InputStreamFrame {
    /// Construct and validate an [`InputStreamFrame`].
    pub fn stream_frame_new(
        frame: GameInputFrame,
        sim_steps: u32,
        should_present: bool,
        spiral_clamped: bool,
    ) -> Result<Self, CadenceInputError> {
        let entry = Self {
            frame,
            sim_steps,
            should_present,
            spiral_clamped,
        };
        entry.stream_frame_validate()?;
        Ok(entry)
    }

    /// Validate quantized axis bounds and step limits for this stream frame.
    pub fn stream_frame_validate(&self) -> Result<(), CadenceInputError> {
        self.frame.game_frame_validate()?;
        if self.sim_steps > HARD_MAX_CATCHUP_TICKS {
            return Err(CadenceInputError::InvalidMaxCatchupTicks);
        }
        Ok(())
    }
}

/// Pre-allocated deterministic input stream recorder (`<= MAX_STREAM_FRAMES = 65_536`).
#[derive(Clone, Debug)]
pub struct InputStreamRecorder {
    header: InputStreamHeader,
    capacity: usize,
    frames: Vec<InputStreamFrame>,
}

impl PartialEq for InputStreamRecorder {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.header == other.header && self.frames == other.frames
    }
}

impl InputStreamRecorder {
    /// Allocate an [`InputStreamRecorder`] with fixed pre-reserved capacity `<= MAX_STREAM_FRAMES`
    /// so steady-state recording and `decode_stream_into` perform zero heap allocations.
    pub fn stream_recorder_with_capacity(
        header: InputStreamHeader,
        capacity: usize,
    ) -> Result<Self, CadenceInputError> {
        header.stream_header_validate()?;
        let _ = validate_stream_frame_count(capacity)?;
        Ok(Self {
            header,
            capacity,
            frames: Vec::with_capacity(capacity),
        })
    }

    /// Number of recorded frames currently stored.
    #[inline]
    pub fn stream_recorder_len(&self) -> usize {
        self.frames.len()
    }

    /// Pre-allocated maximum capacity (`<= MAX_STREAM_FRAMES`).
    #[inline]
    pub const fn stream_recorder_capacity(&self) -> usize {
        self.capacity
    }

    /// Return `true` when zero frames have been recorded.
    #[inline]
    pub fn stream_recorder_is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Return `true` when `stream_recorder_len() >= stream_recorder_capacity()`.
    #[inline]
    pub fn stream_recorder_is_full(&self) -> bool {
        self.frames.len() >= self.capacity
    }

    /// Borrow the stream header.
    #[inline]
    pub const fn stream_recorder_header(&self) -> &InputStreamHeader {
        &self.header
    }

    /// Borrow all recorded [`InputStreamFrame`] entries in chronological order.
    #[inline]
    pub fn stream_recorder_frames(&self) -> &[InputStreamFrame] {
        &self.frames
    }

    /// Clear recorded frames while retaining capacity and updating the header atomically.
    pub fn stream_recorder_clear(
        &mut self,
        header: InputStreamHeader,
    ) -> Result<(), CadenceInputError> {
        header.stream_header_validate()?;
        self.header = header;
        self.frames.clear();
        Ok(())
    }

    /// Append one validated [`InputStreamFrame`] without allocating.
    ///
    /// Enforces capacity, `MAX_STREAM_FRAMES`, player consistency, `sim_steps <= max_catchup_ticks`,
    /// and monotonic `event_ns` ordering. Atomic on `Err`.
    pub fn stream_recorder_push(
        &mut self,
        entry: InputStreamFrame,
    ) -> Result<(), CadenceInputError> {
        self.header.stream_header_validate()?;
        if self.frames.len() >= self.capacity || self.frames.len() >= MAX_STREAM_FRAMES {
            return Err(CadenceInputError::StreamFull);
        }
        entry.stream_frame_validate()?;
        if entry.frame.player != self.header.player {
            return Err(CadenceInputError::ValueOutOfBounds);
        }
        if entry.sim_steps > self.header.max_catchup_ticks {
            return Err(CadenceInputError::InvalidMaxCatchupTicks);
        }
        if let Some(prev) = self.frames.last() {
            if entry.frame.event_ns < prev.frame.event_ns {
                return Err(CadenceInputError::NonMonotonicTimestamp);
            }
        }
        self.frames.push(entry);
        Ok(())
    }

    /// Compute the exact encoded byte length required by [`encode_stream_into`].
    pub fn stream_recorder_encoded_len(&self) -> Result<usize, CadenceInputError> {
        let count = self.frames.len();
        let _ = validate_stream_frame_count(count)?;
        let payload = count
            .checked_mul(STREAM_FRAME_BYTES)
            .ok_or(CadenceInputError::StreamCorrupt)?;
        STREAM_HEADER_BYTES
            .checked_add(payload)
            .and_then(|n| n.checked_add(STREAM_TRAILER_BYTES))
            .ok_or(CadenceInputError::StreamCorrupt)
    }

    /// Compute a canonical 64-bit FNV-1a digest over the header and all recorded frames.
    pub fn stream_recorder_digest_fnv1a(&self) -> Result<u64, CadenceInputError> {
        self.header.stream_header_validate()?;
        let mut h = FNV_OFFSET;
        h = fnv1a_mix_u32(h, self.header.version);
        h = fnv1a_mix_bytes(h, &[self.header.refresh_rate.refresh_kind_u8()]);
        h = fnv1a_mix_u16(h, self.header.refresh_rate.refresh_hz());
        h = fnv1a_mix_u32(h, self.header.max_catchup_ticks);
        h = fnv1a_mix_u64(h, self.header.tick_ns);
        h = fnv1a_mix_f64(h, self.header.deadzone.radial_deadzone)?;
        h = fnv1a_mix_f64(h, self.header.deadzone.axial_deadzone)?;
        h = fnv1a_mix_f64(h, self.header.deadzone.sensitivity_curve)?;
        h = fnv1a_mix_u16(h, self.header.player);
        h = fnv1a_mix_u64(h, self.frames.len() as u64);

        for entry in &self.frames {
            entry.stream_frame_validate()?;
            h = fnv1a_mix_u64(h, entry.frame.tick);
            h = fnv1a_mix_u64(h, entry.frame.event_ns);
            h = fnv1a_mix_u16(h, entry.frame.player);
            h = fnv1a_mix_bytes(h, &[pack_frame_flags(entry)]);
            h = fnv1a_mix_u32(h, entry.sim_steps);
            h = fnv1a_mix_u64(h, entry.frame.held_buttons);
            h = fnv1a_mix_u64(h, entry.frame.pressed_buttons);
            h = fnv1a_mix_u64(h, entry.frame.released_buttons);
            for &ax in &entry.frame.axes {
                h = fnv1a_mix_i16(h, ax);
            }
        }
        Ok(h)
    }
}

/// Summary produced by [`replay_stream_verify`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamReplayReport {
    /// Number of frames verified in chronological order.
    pub frames_verified: usize,
    /// Tick of the final verified frame (`0` when stream is empty).
    pub final_tick: u64,
    /// Event timestamp of the final verified frame (`0` when stream is empty).
    pub final_event_ns: u64,
    /// Canonical 64-bit FNV-1a digest of the verified stream.
    pub stream_digest_fnv1a: u64,
}

#[inline]
fn pack_frame_flags(entry: &InputStreamFrame) -> u8 {
    u8::from(entry.should_present) | (u8::from(entry.spiral_clamped) << 1)
}

#[inline]
const fn unpack_frame_flags(bits: u8) -> Result<(bool, bool), CadenceInputError> {
    if bits > 0x03 {
        return Err(CadenceInputError::StreamCorrupt);
    }
    Ok(((bits & 0x01) != 0, (bits & 0x02) != 0))
}

/// Serialize `recorder` into caller-owned `out` (`WCIS` v1) with zero heap allocations.
///
/// Atomic on `Err`: validates the header, all frames, monotonic timestamps, and
/// `out.len() >= total_len` before writing any byte to `out`.
pub fn encode_stream_into(
    recorder: &InputStreamRecorder,
    out: &mut [u8],
) -> Result<usize, CadenceInputError> {
    recorder.header.stream_header_validate()?;
    let frame_count = recorder.frames.len();
    let _ = validate_stream_frame_count(frame_count)?;
    let mut prev_ns: Option<u64> = None;
    for entry in &recorder.frames {
        entry.stream_frame_validate()?;
        if entry.frame.player != recorder.header.player {
            return Err(CadenceInputError::ValueOutOfBounds);
        }
        if entry.sim_steps > recorder.header.max_catchup_ticks {
            return Err(CadenceInputError::InvalidMaxCatchupTicks);
        }
        if let Some(p) = prev_ns {
            if entry.frame.event_ns < p {
                return Err(CadenceInputError::NonMonotonicTimestamp);
            }
        }
        prev_ns = Some(entry.frame.event_ns);
    }

    let total_len = recorder.stream_recorder_encoded_len()?;
    let target = out
        .get_mut(..total_len)
        .ok_or(CadenceInputError::BufferTooSmall)?;

    let mut w = ByteWriter::new(target);
    w.write_bytes(&STREAM_MAGIC)?;
    w.write_u32(recorder.header.version)?;
    w.write_bytes(&[recorder.header.refresh_rate.refresh_kind_u8(), 0])?;
    w.write_u16(recorder.header.refresh_rate.refresh_hz())?;
    w.write_u32(recorder.header.max_catchup_ticks)?;
    w.write_u64(recorder.header.tick_ns)?;
    w.write_f64(recorder.header.deadzone.radial_deadzone)?;
    w.write_f64(recorder.header.deadzone.axial_deadzone)?;
    w.write_f64(recorder.header.deadzone.sensitivity_curve)?;
    w.write_u16(recorder.header.player)?;
    w.write_u16(0)?;
    w.write_u32(frame_count as u32)?;

    for entry in &recorder.frames {
        w.write_u64(entry.frame.tick)?;
        w.write_u64(entry.frame.event_ns)?;
        w.write_u16(entry.frame.player)?;
        w.write_bytes(&[pack_frame_flags(entry), 0])?;
        w.write_u32(entry.sim_steps)?;
        w.write_u64(entry.frame.held_buttons)?;
        w.write_u64(entry.frame.pressed_buttons)?;
        w.write_u64(entry.frame.released_buttons)?;
        for &ax in &entry.frame.axes {
            w.write_i16(ax)?;
        }
    }

    let body_len = total_len - STREAM_TRAILER_BYTES;
    let checksum = {
        let body = target
            .get(..body_len)
            .ok_or(CadenceInputError::StreamCorrupt)?;
        fnv1a_mix_bytes(FNV_OFFSET, body)
    };
    let trailer = target
        .get_mut(body_len..total_len)
        .ok_or(CadenceInputError::StreamCorrupt)?;
    trailer.copy_from_slice(&checksum.to_le_bytes());

    Ok(total_len)
}

fn parse_header_and_verify_checksum(
    bytes: &[u8],
) -> Result<(InputStreamHeader, usize), CadenceInputError> {
    if bytes.len() < STREAM_HEADER_BYTES + STREAM_TRAILER_BYTES || bytes.len() > MAX_STREAM_BYTES {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let magic = bytes.get(0..4).ok_or(CadenceInputError::StreamCorrupt)?;
    if magic != STREAM_MAGIC {
        return Err(CadenceInputError::StreamCorrupt);
    }

    let header_slice = bytes
        .get(4..STREAM_HEADER_BYTES)
        .ok_or(CadenceInputError::StreamCorrupt)?;
    let mut r = ByteReader::new(header_slice);
    let version = r.read_u32()?;
    if version != STREAM_VERSION {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let refresh_kind = r.read_u8()?;
    let reserved0 = r.read_u8()?;
    if reserved0 != 0 {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let refresh_hz = r.read_u16()?;
    let refresh_rate = RefreshRate::refresh_from_wire(refresh_kind, refresh_hz)?;
    let max_catchup_ticks = r.read_u32()?;
    let tick_ns = r.read_u64()?;
    let radial_deadzone = r.read_f64()?;
    let axial_deadzone = r.read_f64()?;
    let sensitivity_curve = r.read_f64()?;
    let player = r.read_u16()?;
    let reserved1 = r.read_u16()?;
    if reserved1 != 0 {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let frame_count = r.read_u32()? as usize;

    let _ = validate_stream_blob_bytes(bytes.len(), frame_count)
        .map_err(|_| CadenceInputError::StreamCorrupt)?;

    let deadzone = DeadzoneConfig::deadzone_new(radial_deadzone, axial_deadzone, sensitivity_curve)
        .map_err(|_| CadenceInputError::StreamCorrupt)?;
    let header = InputStreamHeader {
        version,
        refresh_rate,
        max_catchup_ticks,
        tick_ns,
        deadzone,
        player,
    };
    header
        .stream_header_validate()
        .map_err(|_| CadenceInputError::StreamCorrupt)?;

    // Verify FNV-1a 64-bit checksum over Header + Frames.
    let body_len = bytes.len() - STREAM_TRAILER_BYTES;
    let body = bytes
        .get(..body_len)
        .ok_or(CadenceInputError::StreamCorrupt)?;
    let trailer = bytes
        .get(body_len..)
        .ok_or(CadenceInputError::StreamCorrupt)?;
    let mut tr_reader = ByteReader::new(trailer);
    let expected_checksum = tr_reader.read_u64()?;
    let actual_checksum = fnv1a_mix_bytes(FNV_OFFSET, body);
    if expected_checksum != actual_checksum {
        return Err(CadenceInputError::StreamCorrupt);
    }

    Ok((header, frame_count))
}

fn decode_one_frame(
    r: &mut ByteReader<'_>,
    header: &InputStreamHeader,
) -> Result<InputStreamFrame, CadenceInputError> {
    let tick = r.read_u64()?;
    let event_ns = r.read_u64()?;
    let player = r.read_u16()?;
    if player != header.player {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let flags = r.read_u8()?;
    let (should_present, spiral_clamped) = unpack_frame_flags(flags)?;
    let reserved = r.read_u8()?;
    if reserved != 0 {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let sim_steps = r.read_u32()?;
    if sim_steps > header.max_catchup_ticks {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let held_buttons = r.read_u64()?;
    let pressed_buttons = r.read_u64()?;
    let released_buttons = r.read_u64()?;

    let axis_bytes = r.read_slice(AXIS_SLOT_COUNT * 2)?;
    let (axis_chunks, rem) = axis_bytes.as_chunks::<2>();
    if !rem.is_empty() || axis_chunks.len() != AXIS_SLOT_COUNT {
        return Err(CadenceInputError::StreamCorrupt);
    }
    let mut axes: AxisArray = [0; AXIS_SLOT_COUNT];
    for (dst, raw_pair) in axes.iter_mut().zip(axis_chunks.iter()) {
        let val = i16::from_le_bytes(*raw_pair);
        let _ = validate_axis_sym(i32::from(val)).map_err(|_| CadenceInputError::StreamCorrupt)?;
        *dst = val;
    }

    Ok(InputStreamFrame {
        frame: GameInputFrame {
            player,
            tick,
            event_ns,
            held_buttons,
            pressed_buttons,
            released_buttons,
            axes,
        },
        sim_steps,
        should_present,
        spiral_clamped,
    })
}

/// Decode a `WCIS` v1 binary stream directly into a pre-allocated [`InputStreamRecorder`]
/// with **zero heap allocations**.
///
/// Atomic on `Err`: validates the header, exact length, FNV-1a checksum,
/// `frame_count <= recorder.stream_recorder_capacity()`, and every frame's fields
/// and monotonic `event_ns` order before clearing or writing into `recorder`.
pub fn decode_stream_into(
    bytes: &[u8],
    recorder: &mut InputStreamRecorder,
) -> Result<usize, CadenceInputError> {
    let (header, frame_count) = parse_header_and_verify_checksum(bytes)?;
    if frame_count > recorder.stream_recorder_capacity() {
        return Err(CadenceInputError::BufferTooSmall);
    }

    let payload_end = bytes.len() - STREAM_TRAILER_BYTES;
    let payload = bytes
        .get(STREAM_HEADER_BYTES..payload_end)
        .ok_or(CadenceInputError::StreamCorrupt)?;

    // Pass 1: validate every frame without touching `recorder`.
    let mut pass1 = ByteReader::new(payload);
    let mut prev_ns: Option<u64> = None;
    for _ in 0..frame_count {
        let entry = decode_one_frame(&mut pass1, &header)?;
        if let Some(p) = prev_ns {
            if entry.frame.event_ns < p {
                return Err(CadenceInputError::StreamCorrupt);
            }
        }
        prev_ns = Some(entry.frame.event_ns);
    }

    // Pass 2: commit into `recorder` with zero allocations.
    recorder.stream_recorder_clear(header)?;
    let mut pass2 = ByteReader::new(payload);
    for _ in 0..frame_count {
        let entry = decode_one_frame(&mut pass2, &header)?;
        recorder.frames.push(entry);
    }

    Ok(frame_count)
}

/// Decode and validate a `WCIS` v1 binary stream into a newly allocated [`InputStreamRecorder`].
pub fn decode_stream_from_bytes(bytes: &[u8]) -> Result<InputStreamRecorder, CadenceInputError> {
    let (header, frame_count) = parse_header_and_verify_checksum(bytes)?;
    let mut recorder = InputStreamRecorder::stream_recorder_with_capacity(header, frame_count)?;
    let _ = decode_stream_into(bytes, &mut recorder)?;
    Ok(recorder)
}

/// Replay-verify every frame in `recorder` against `game_input_frame` symmetric
/// invariants, monotonic timestamps, and canonical FNV-1a stream digest.
pub fn replay_stream_verify(
    recorder: &InputStreamRecorder,
) -> Result<StreamReplayReport, CadenceInputError> {
    recorder.header.stream_header_validate()?;
    let mut prev_ns: Option<u64> = None;
    let mut final_tick = 0_u64;
    let mut final_event_ns = 0_u64;

    for entry in &recorder.frames {
        entry.stream_frame_validate()?;
        if entry.frame.player != recorder.header.player {
            return Err(CadenceInputError::ValueOutOfBounds);
        }
        if entry.sim_steps > recorder.header.max_catchup_ticks {
            return Err(CadenceInputError::InvalidMaxCatchupTicks);
        }
        if let Some(p) = prev_ns {
            if entry.frame.event_ns < p {
                return Err(CadenceInputError::NonMonotonicTimestamp);
            }
        }
        prev_ns = Some(entry.frame.event_ns);
        final_tick = entry.frame.tick;
        final_event_ns = entry.frame.event_ns;
    }

    let digest = recorder.stream_recorder_digest_fnv1a()?;
    Ok(StreamReplayReport {
        frames_verified: recorder.frames.len(),
        final_tick,
        final_event_ns,
        stream_digest_fnv1a: digest,
    })
}
