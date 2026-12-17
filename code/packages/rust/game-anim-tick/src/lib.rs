//! # Deterministic Tick-Based 2D Sprite Animation (`game-anim-tick`, `GBL-056`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! 100% pure integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop
//! deterministic 2D sprite clip player, frame-event/hitbox emitter, and finite
//! state machine.
//!
//! ## Architectural Overview
//!
//! ```text
//!   [ AnimClip / AnimBank ]  (immutable/reusable library, <= 256 clips, <= 16_384 frames)
//!             │
//!             ▼
//!   [ AnimPlayer ]           (Copy, <= 64 bytes; rational speed num/den in 1..=16)
//!       │  step(bank, delta_ticks <= 10_000, out_events)
//!       ├──► OnceHold : 0 -> 1 -> ... -> n-1 (hold, finished = true)
//!       ├──► Loop     : 0 -> 1 -> ... -> n-1 -> 0 -> ...
//!       └──► PingPong : 0 -> 1 -> ... -> n-1 -> n-2 -> ... -> 0 -> ...
//!             │
//!             ▼
//!   [ AnimEvent[] + AnimFrame(sprite_tile, offset, flip, hitbox) ]
//!             ▲
//!             │ trigger(...) / step_with_auto_transition(...)
//!   [ AnimStateMachine ]     (fixed-capacity <= 64 states, <= 256 sorted transitions)
//! ```
//!
//! ## Rational Integer Speed Accumulator
//!
//! Instead of floating-point time scaling (`dt * 1.5`), [`AnimPlayer`] tracks
//! `speed_num: u16` (`1..=16`), `speed_den: u16` (`1..=16`), and
//! `speed_accum: u32` (`< speed_den`). Each simulation tick adds `speed_num`
//! sub-ticks; whenever `speed_accum >= speed_den`, `speed_accum / speed_den`
//! animation ticks advance and the remainder stays in `speed_accum`.
//!
//! Because `delta_ticks <= MAX_STEP_TICKS (10_000)` and `speed_num <= 16`,
//! `speed_accum + speed_num` never exceeds `31`, and stepping `a` ticks then
//! `b` ticks is bit-for-bit identical to stepping `a + b` ticks in one call.
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json` with zero clock, filesystem, network, process,
//!   or thread access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Pure Integer Determinism:** Zero `f32`/`f64`/`libm` usage anywhere.
//! * **Bounded Execution (`CWE-400` / `CWE-835`):** Enforces `MAX_CLIPS = 256`,
//!   `MAX_FRAMES_PER_CLIP = 256`, `MAX_TOTAL_FRAMES = 16_384`,
//!   `MAX_STEP_TICKS = 10_000`, `MAX_STATES = 64`, `MAX_TRANSITIONS = 256`,
//!   and `duration_ticks >= 1`.
//! * **Atomic Rollback on `Err`:** Every mutating method computes candidate
//!   state in local stack values and verifies `out_events` capacity before
//!   committing, leaving `self`, `player`, and `out_events` byte-for-byte
//!   unchanged on any error.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Maximum number of clips stored in an [`AnimBank`] (`256`, `CWE-400`).
pub const MAX_CLIPS: usize = 256;

/// Maximum number of frames permitted in a single [`AnimClip`] (`256`, `CWE-400`).
pub const MAX_FRAMES_PER_CLIP: usize = 256;

/// Maximum total frames across all clips in an [`AnimBank`] (`16_384`, `CWE-400`).
pub const MAX_TOTAL_FRAMES: usize = 16_384;

/// Maximum simulation delta ticks accepted by a single `step` call (`10_000`, `CWE-835`).
pub const MAX_STEP_TICKS: u32 = 10_000;

/// Minimum rational playback speed numerator or denominator (`1`).
pub const MIN_SPEED_RATIO: u16 = 1;

/// Maximum rational playback speed numerator or denominator (`16`).
pub const MAX_SPEED_RATIO: u16 = 16;

/// Maximum number of states in an [`AnimStateMachine`] (`64`, `CWE-400`).
pub const MAX_STATES: usize = 64;

/// Maximum number of transition rules in an [`AnimStateMachine`] (`256`, `CWE-400`).
pub const MAX_TRANSITIONS: usize = 256;

/// Sentinel `event_tag` meaning "do not emit an [`AnimEvent`] on frame entry".
pub const NO_EVENT_TAG: u16 = 0;

/// Fixed stack staging capacity for single-pass atomic event emission.
const STACK_EVENT_STAGE: usize = 32;

/// Identifier of a clip within an [`AnimBank`] (`0..bank.clip_count()`).
pub type ClipId = u16;

/// Identifier of a state within an [`AnimStateMachine`] (`0..sm.state_count()`).
pub type StateId = u16;

/// Identifier of a transition trigger passed to [`AnimStateMachine::trigger`].
pub type TriggerId = u16;

/// Compile-time guarantee that [`AnimPlayer`] stays compact (`<= 64` bytes).
const _: () = assert!(core::mem::size_of::<AnimPlayer>() <= 64);

/// Errors returned by `game-anim-tick` constructors, validators, and steppers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimError {
    /// A frame had `duration_ticks == 0` (must be `>= 1`).
    ZeroFrameDuration,
    /// A clip was constructed with zero frames.
    EmptyClip,
    /// A clip exceeded [`MAX_FRAMES_PER_CLIP`] (`256`).
    TooManyFramesInClip,
    /// An [`AnimBank`] exceeded [`MAX_CLIPS`] (`256`).
    TooManyClips,
    /// An [`AnimBank`] exceeded [`MAX_TOTAL_FRAMES`] (`16_384`).
    TooManyTotalFrames,
    /// A `clip_id` was outside `0..bank.clip_count()`.
    InvalidClipId,
    /// A `frame_index` was outside `0..clip.len()`.
    InvalidFrameIndex,
    /// `delta_ticks` exceeded [`MAX_STEP_TICKS`] (`10_000`, `CWE-835`).
    StepTicksTooLarge,
    /// Speed numerator or denominator was outside `1..=16` (`CWE-369`).
    InvalidSpeedRatio,
    /// Caller-provided `out_events` slice could not hold all emitted events.
    EventBufferTooSmall,
    /// A state ID was outside `0..state_count`.
    InvalidStateId,
    /// A state machine was constructed with zero states.
    EmptyStateMachine,
    /// A state machine exceeded [`MAX_STATES`] (`64`).
    TooManyStates,
    /// A state machine exceeded [`MAX_TRANSITIONS`] (`256`).
    TooManyTransitions,
    /// Duplicate `(from_state, trigger_id)` transition rule.
    DuplicateTransition,
    /// Checked integer arithmetic overflow (`CWE-190`).
    ArithmeticOverflow,
    /// [`AnimPlayer`] carried an inconsistent internal invariant.
    InvalidPlayerState,
}

impl core::fmt::Display for AnimError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let msg = match self {
            Self::ZeroFrameDuration => "frame duration_ticks must be >= 1",
            Self::EmptyClip => "animation clip must contain at least one frame",
            Self::TooManyFramesInClip => "clip frame count exceeds MAX_FRAMES_PER_CLIP (256)",
            Self::TooManyClips => "bank clip count exceeds MAX_CLIPS (256)",
            Self::TooManyTotalFrames => "bank total frame count exceeds MAX_TOTAL_FRAMES (16384)",
            Self::InvalidClipId => "clip_id is out of range for AnimBank",
            Self::InvalidFrameIndex => "frame_index is out of range for clip",
            Self::StepTicksTooLarge => "delta_ticks exceeds MAX_STEP_TICKS (10000)",
            Self::InvalidSpeedRatio => "speed numerator and denominator must be in 1..=16",
            Self::EventBufferTooSmall => "out_events buffer is too small for emitted frame events",
            Self::InvalidStateId => "state_id is out of range for AnimStateMachine",
            Self::EmptyStateMachine => "state machine must contain at least one state",
            Self::TooManyStates => "state count exceeds MAX_STATES (64)",
            Self::TooManyTransitions => "transition count exceeds MAX_TRANSITIONS (256)",
            Self::DuplicateTransition => "duplicate (from_state, trigger_id) transition rule",
            Self::ArithmeticOverflow => "integer arithmetic overflow",
            Self::InvalidPlayerState => "AnimPlayer state invariant violated",
        };
        f.write_str(msg)
    }
}

// ---------------------------------------------------------------------------
// Warrant Contract Scalar Validators (`game-anim-tick.warrant`)
// ---------------------------------------------------------------------------

/// Validates a frame duration in ticks (`>= 1`).
pub const fn validate_frame_duration(duration_ticks: u16) -> Result<bool, AnimError> {
    if duration_ticks >= 1 {
        Ok(true)
    } else {
        Err(AnimError::ZeroFrameDuration)
    }
}

/// Validates a single clip's frame count (`1..=MAX_FRAMES_PER_CLIP`).
pub const fn validate_clip_frame_count(frame_count: usize) -> Result<bool, AnimError> {
    if frame_count == 0 {
        Err(AnimError::EmptyClip)
    } else if frame_count > MAX_FRAMES_PER_CLIP {
        Err(AnimError::TooManyFramesInClip)
    } else {
        Ok(true)
    }
}

/// Validates a bank's clip count (`<= MAX_CLIPS`).
pub const fn validate_bank_clip_count(clip_count: usize) -> Result<bool, AnimError> {
    if clip_count <= MAX_CLIPS {
        Ok(true)
    } else {
        Err(AnimError::TooManyClips)
    }
}

/// Validates a bank's total frame count (`<= MAX_TOTAL_FRAMES`).
pub const fn validate_bank_total_frames(total_frames: usize) -> Result<bool, AnimError> {
    if total_frames <= MAX_TOTAL_FRAMES {
        Ok(true)
    } else {
        Err(AnimError::TooManyTotalFrames)
    }
}

/// Validates a simulation step delta (`<= MAX_STEP_TICKS`, `CWE-835`).
pub const fn validate_step_ticks(delta_ticks: u32) -> Result<bool, AnimError> {
    if delta_ticks <= MAX_STEP_TICKS {
        Ok(true)
    } else {
        Err(AnimError::StepTicksTooLarge)
    }
}

/// Validates a rational playback speed `speed_num / speed_den` (`1..=16`, `CWE-369`).
pub const fn validate_speed_ratio(speed_num: u16, speed_den: u16) -> Result<bool, AnimError> {
    if speed_num >= MIN_SPEED_RATIO
        && speed_num <= MAX_SPEED_RATIO
        && speed_den >= MIN_SPEED_RATIO
        && speed_den <= MAX_SPEED_RATIO
    {
        Ok(true)
    } else {
        Err(AnimError::InvalidSpeedRatio)
    }
}

/// Validates a state machine's state count (`1..=MAX_STATES`).
pub const fn validate_state_count(state_count: usize) -> Result<bool, AnimError> {
    if state_count == 0 {
        Err(AnimError::EmptyStateMachine)
    } else if state_count > MAX_STATES {
        Err(AnimError::TooManyStates)
    } else {
        Ok(true)
    }
}

/// Validates a state machine's transition count (`<= MAX_TRANSITIONS`).
pub const fn validate_transition_count(transition_count: usize) -> Result<bool, AnimError> {
    if transition_count <= MAX_TRANSITIONS {
        Ok(true)
    } else {
        Err(AnimError::TooManyTransitions)
    }
}

// ---------------------------------------------------------------------------
// Clip, Frame, Hitbox, and Bank Data Model
// ---------------------------------------------------------------------------

/// Playback behavior when a clip reaches an endpoint.
///
/// | Mode       | Sequence for `N = 3` (`0, 1, 2`)       | `finished` becomes `true` |
/// |------------|----------------------------------------|---------------------------|
/// | `OnceHold` | `0 -> 1 -> 2` (holds `2`)              | Yes, on completing `n-1`  |
/// | `Loop`     | `0 -> 1 -> 2 -> 0 -> 1 -> ...`         | Never                     |
/// | `PingPong` | `0 -> 1 -> 2 -> 1 -> 0 -> 1 -> ...`    | Never                     |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopMode {
    /// Plays forward once and holds on the final frame with `finished = true`.
    OnceHold,
    /// Wraps seamlessly from the last frame back to frame `0`.
    Loop,
    /// Reverses direction at endpoints without duplicating endpoint frames.
    PingPong,
}

/// Axis-aligned integer hitbox/hurtbox attached to an [`AnimFrame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct AnimBox {
    /// Horizontal offset in pixels relative to the sprite anchor.
    pub x: i16,
    /// Vertical offset in pixels relative to the sprite anchor.
    pub y: i16,
    /// Width in pixels (`0` denotes an inactive hitbox).
    pub w: u16,
    /// Height in pixels (`0` denotes an inactive hitbox).
    pub h: u16,
}

impl AnimBox {
    /// Constructs a new [`AnimBox`].
    pub const fn new(x: i16, y: i16, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }

    /// Returns `true` when either width or height is zero.
    pub const fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }
}

/// One keyframe of a 2D sprite animation clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnimFrame {
    /// Atlas or sprite-sheet tile identifier.
    pub sprite_tile: u16,
    /// Number of animation ticks this frame remains active (`>= 1`).
    pub duration_ticks: u16,
    /// Horizontal render offset in pixels.
    pub offset_x_px: i16,
    /// Vertical render offset in pixels.
    pub offset_y_px: i16,
    /// Horizontal mirror flag.
    pub flip_x: bool,
    /// Vertical mirror flag.
    pub flip_y: bool,
    /// Frame-entry event tag (`0` = none, `1..=65535` = user-defined event).
    pub event_tag: u16,
    /// Frame-local hitbox/hurtbox bounds.
    pub hitbox: AnimBox,
}

impl AnimFrame {
    /// Constructs and validates a frame (`duration_ticks >= 1`).
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        sprite_tile: u16,
        duration_ticks: u16,
        offset_x_px: i16,
        offset_y_px: i16,
        flip_x: bool,
        flip_y: bool,
        event_tag: u16,
        hitbox: AnimBox,
    ) -> Result<Self, AnimError> {
        if let Err(err) = validate_frame_duration(duration_ticks) {
            return Err(err);
        }
        Ok(Self {
            sprite_tile,
            duration_ticks,
            offset_x_px,
            offset_y_px,
            flip_x,
            flip_y,
            event_tag,
            hitbox,
        })
    }

    /// Validates that this frame satisfies all structural invariants.
    pub const fn validate(&self) -> Result<(), AnimError> {
        match validate_frame_duration(self.duration_ticks) {
            Ok(_) => Ok(()),
            Err(err) => Err(err),
        }
    }
}

/// Validated standalone 2D sprite animation clip (`1..=256` frames).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimClip {
    loop_mode: LoopMode,
    frames: Vec<AnimFrame>,
}

impl AnimClip {
    /// Validates and builds an [`AnimClip`] from `frames`.
    pub fn new(loop_mode: LoopMode, frames: &[AnimFrame]) -> Result<Self, AnimError> {
        validate_clip_frames(frames)?;
        Ok(Self {
            loop_mode,
            frames: frames.to_vec(),
        })
    }

    /// Returns the clip's [`LoopMode`].
    pub const fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    /// Returns the validated frame slice.
    pub fn frames(&self) -> &[AnimFrame] {
        &self.frames
    }

    /// Returns the number of frames in this clip (`1..=MAX_FRAMES_PER_CLIP`).
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Always returns `false` because empty clips are rejected on construction.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Returns the total duration of one forward pass in animation ticks.
    pub fn total_duration_ticks(&self) -> u32 {
        let mut total = 0_u32;
        for frame in &self.frames {
            total = total.saturating_add(u32::from(frame.duration_ticks));
        }
        total
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ClipEntry {
    loop_mode: LoopMode,
    start: u16,
    len: u16,
}

/// Bounded, immutable-during-playback library of 2D sprite animation clips.
///
/// Stores all frames in one contiguous slice (`<= MAX_TOTAL_FRAMES = 16_384`)
/// across at most [`MAX_CLIPS`] (`256`) clips so thousands of [`AnimPlayer`]
/// entities can share one bank with `O(1)` lookup and zero hot-loop allocation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnimBank {
    clips: Vec<ClipEntry>,
    frames: Vec<AnimFrame>,
}

impl AnimBank {
    /// Creates an empty [`AnimBank`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an [`AnimBank`] with pre-allocated bounded storage.
    pub fn with_capacity(clip_capacity: usize, frame_capacity: usize) -> Result<Self, AnimError> {
        validate_bank_clip_count(clip_capacity)?;
        validate_bank_total_frames(frame_capacity)?;
        Ok(Self {
            clips: Vec::with_capacity(clip_capacity),
            frames: Vec::with_capacity(frame_capacity),
        })
    }

    /// Builds an [`AnimBank`] from a slice of validated [`AnimClip`]s.
    pub fn from_clips(clips: &[AnimClip]) -> Result<Self, AnimError> {
        validate_bank_clip_count(clips.len())?;
        let mut total_frames = 0_usize;
        for clip in clips {
            validate_clip_frames(clip.frames())?;
            total_frames = total_frames
                .checked_add(clip.len())
                .ok_or(AnimError::ArithmeticOverflow)?;
            validate_bank_total_frames(total_frames)?;
        }

        let mut bank = Self::with_capacity(clips.len(), total_frames)?;
        for clip in clips {
            bank.add_clip(clip.loop_mode(), clip.frames())?;
        }
        Ok(bank)
    }

    /// Validates and appends a clip, returning its [`ClipId`].
    ///
    /// Leaves `self` completely unchanged on any error.
    pub fn add_clip(
        &mut self,
        loop_mode: LoopMode,
        frames: &[AnimFrame],
    ) -> Result<ClipId, AnimError> {
        validate_clip_frames(frames)?;

        let next_clip_count = self
            .clips
            .len()
            .checked_add(1)
            .ok_or(AnimError::ArithmeticOverflow)?;
        validate_bank_clip_count(next_clip_count)?;

        let next_total_frames = self
            .frames
            .len()
            .checked_add(frames.len())
            .ok_or(AnimError::ArithmeticOverflow)?;
        validate_bank_total_frames(next_total_frames)?;

        let clip_id = u16::try_from(self.clips.len()).map_err(|_| AnimError::TooManyClips)?;
        let start = u16::try_from(self.frames.len()).map_err(|_| AnimError::TooManyTotalFrames)?;
        let len = u16::try_from(frames.len()).map_err(|_| AnimError::TooManyFramesInClip)?;

        self.frames.extend_from_slice(frames);
        self.clips.push(ClipEntry {
            loop_mode,
            start,
            len,
        });
        Ok(clip_id)
    }

    /// Appends a pre-built [`AnimClip`] to the bank, returning its [`ClipId`].
    pub fn push_clip(&mut self, clip: &AnimClip) -> Result<ClipId, AnimError> {
        self.add_clip(clip.loop_mode(), clip.frames())
    }

    /// Returns the number of clips currently stored (`<= MAX_CLIPS`).
    pub fn clip_count(&self) -> usize {
        self.clips.len()
    }

    /// Returns the total number of frames stored across all clips (`<= MAX_TOTAL_FRAMES`).
    pub fn total_frames(&self) -> usize {
        self.frames.len()
    }

    /// Returns the [`LoopMode`] for `clip_id`.
    pub fn clip_loop_mode(&self, clip_id: ClipId) -> Result<LoopMode, AnimError> {
        Ok(self.clip_entry(clip_id)?.loop_mode)
    }

    /// Returns the validated frame slice for `clip_id`.
    pub fn clip_frames(&self, clip_id: ClipId) -> Result<&[AnimFrame], AnimError> {
        let entry = self.clip_entry(clip_id)?;
        let start = usize::from(entry.start);
        let len = usize::from(entry.len);
        let end = start
            .checked_add(len)
            .ok_or(AnimError::ArithmeticOverflow)?;
        self.frames.get(start..end).ok_or(AnimError::InvalidClipId)
    }

    /// Returns the total forward duration in animation ticks for `clip_id`.
    pub fn clip_duration_ticks(&self, clip_id: ClipId) -> Result<u32, AnimError> {
        let frames = self.clip_frames(clip_id)?;
        let mut total = 0_u32;
        for frame in frames {
            total = total.saturating_add(u32::from(frame.duration_ticks));
        }
        Ok(total)
    }

    /// Returns a specific [`AnimFrame`] from `clip_id`.
    pub fn frame(&self, clip_id: ClipId, frame_index: u16) -> Result<AnimFrame, AnimError> {
        let frames = self.clip_frames(clip_id)?;
        frames
            .get(usize::from(frame_index))
            .copied()
            .ok_or(AnimError::InvalidFrameIndex)
    }

    fn clip_entry(&self, clip_id: ClipId) -> Result<ClipEntry, AnimError> {
        self.clips
            .get(usize::from(clip_id))
            .copied()
            .ok_or(AnimError::InvalidClipId)
    }
}

fn validate_clip_frames(frames: &[AnimFrame]) -> Result<(), AnimError> {
    validate_clip_frame_count(frames.len())?;
    for frame in frames {
        frame.validate()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Events, Summary, and Zero-Alloc AnimPlayer
// ---------------------------------------------------------------------------

/// Frame-entry event emitted whenever playback enters a frame with `event_tag != 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnimEvent {
    /// Clip that emitted the event.
    pub clip_id: ClipId,
    /// Frame index entered within `clip_id`.
    pub frame_index: u16,
    /// Non-zero user event tag (`1..=65535`).
    pub event_tag: u16,
    /// Simulation tick offset (`0..delta_ticks`) within the `step` call.
    pub tick_offset: u32,
}

/// Telemetry returned by [`AnimPlayer::step`] and [`AnimStateMachine::step_with_auto_transition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct StepSummary {
    /// Active clip ID at the end of the step.
    pub clip_id: ClipId,
    /// Active frame index at the end of the step.
    pub frame_index: u16,
    /// Active sprite tile at the end of the step.
    pub sprite_tile: u16,
    /// Simulation ticks requested (`delta_ticks`).
    pub sim_ticks: u32,
    /// Animation ticks actually consumed while unpaused and unfinished.
    pub anim_ticks_advanced: u32,
    /// Number of frame transitions (including single-frame cycle wraps).
    pub frame_transitions: u32,
    /// Number of [`AnimEvent`] entries written into `out_events`.
    pub events_emitted: usize,
    /// Completed playback cycles so far (saturating at `u32::MAX`).
    pub cycle_count: u32,
    /// `true` once a [`LoopMode::OnceHold`] clip has completed and is holding.
    pub finished: bool,
}

/// Per-entity, zero-allocation (`Copy`, `<= 64` bytes) sprite animation player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnimPlayer {
    clip_id: ClipId,
    frame_index: u16,
    ticks_in_frame: u16,
    speed_num: u16,
    speed_den: u16,
    direction: i8,
    finished: bool,
    paused: bool,
    cycle_count: u32,
    speed_accum: u32,
}

impl AnimPlayer {
    /// Creates a new [`AnimPlayer`] positioned at frame `0` of `clip_id` at `1/1` speed.
    pub fn new(bank: &AnimBank, clip_id: ClipId) -> Result<Self, AnimError> {
        Self::new_with_speed(bank, clip_id, 1, 1)
    }

    /// Creates a new [`AnimPlayer`] with rational speed `speed_num / speed_den` (`1..=16`).
    pub fn new_with_speed(
        bank: &AnimBank,
        clip_id: ClipId,
        speed_num: u16,
        speed_den: u16,
    ) -> Result<Self, AnimError> {
        let _ = bank.clip_frames(clip_id)?;
        validate_speed_ratio(speed_num, speed_den)?;
        Ok(Self {
            clip_id,
            frame_index: 0,
            ticks_in_frame: 0,
            speed_num,
            speed_den,
            direction: 1,
            finished: false,
            paused: false,
            cycle_count: 0,
            speed_accum: 0,
        })
    }

    /// Reconstructs an [`AnimPlayer`] from a persisted/checkpointed state,
    /// validating every invariant against `bank` (`CWE-20`).
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        bank: &AnimBank,
        clip_id: ClipId,
        frame_index: u16,
        ticks_in_frame: u16,
        direction: i8,
        finished: bool,
        cycle_count: u32,
        paused: bool,
        speed_num: u16,
        speed_den: u16,
        speed_accum: u32,
    ) -> Result<Self, AnimError> {
        let candidate = Self {
            clip_id,
            frame_index,
            ticks_in_frame,
            speed_num,
            speed_den,
            direction,
            finished,
            paused,
            cycle_count,
            speed_accum,
        };
        let _ = candidate.validate_for_bank(bank)?;
        Ok(candidate)
    }

    /// Switches playback to `clip_id` (or restarts if `restart_if_same` is `true`).
    ///
    /// Preserves `paused` and rational `speed_num / speed_den`. When the clip
    /// starts or restarts, resets `frame_index`, `ticks_in_frame`, `cycle_count`,
    /// `finished`, and `speed_accum`, and returns `Some(AnimEvent)` if frame `0`
    /// carries a non-zero `event_tag`.
    pub fn play(
        &mut self,
        bank: &AnimBank,
        clip_id: ClipId,
        restart_if_same: bool,
    ) -> Result<Option<AnimEvent>, AnimError> {
        let frames = bank.clip_frames(clip_id)?;
        if self.clip_id == clip_id && !restart_if_same {
            // Still validate existing frame_index so mismatched banks fail closed.
            if usize::from(self.frame_index) >= frames.len() {
                return Err(AnimError::InvalidFrameIndex);
            }
            return Ok(None);
        }

        let first = frames.first().copied().ok_or(AnimError::EmptyClip)?;
        self.clip_id = clip_id;
        self.frame_index = 0;
        self.ticks_in_frame = 0;
        self.direction = 1;
        self.finished = false;
        self.cycle_count = 0;
        self.speed_accum = 0;

        if first.event_tag != NO_EVENT_TAG {
            Ok(Some(AnimEvent {
                clip_id,
                frame_index: 0,
                event_tag: first.event_tag,
                tick_offset: 0,
            }))
        } else {
            Ok(None)
        }
    }

    /// Pauses or resumes animation playback without resetting position or speed.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Returns `true` if playback is paused.
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Sets rational playback speed `speed_num / speed_den` (`1..=16`).
    ///
    /// Resets the fractional sub-tick accumulator to `0` on success; leaves
    /// `self` untouched on error.
    pub fn set_speed(&mut self, speed_num: u16, speed_den: u16) -> Result<(), AnimError> {
        validate_speed_ratio(speed_num, speed_den)?;
        self.speed_num = speed_num;
        self.speed_den = speed_den;
        self.speed_accum = 0;
        Ok(())
    }

    /// Returns the active [`AnimFrame`] after validating player invariants against `bank`.
    pub fn current_frame(&self, bank: &AnimBank) -> Result<AnimFrame, AnimError> {
        let (frames, _) = self.validate_for_bank(bank)?;
        frames
            .get(usize::from(self.frame_index))
            .copied()
            .ok_or(AnimError::InvalidFrameIndex)
    }

    /// Advances playback deterministically by `delta_ticks` (`<= MAX_STEP_TICKS`).
    ///
    /// Emits frame-entry events in exact chronological order into `out_events`.
    /// If `clip_id` is invalid, player invariants fail, `delta_ticks > 10_000`,
    /// or `out_events` overflows, both `self` and `out_events` are left
    /// byte-for-byte unchanged (atomic rollback).
    pub fn step(
        &mut self,
        bank: &AnimBank,
        delta_ticks: u32,
        out_events: &mut [AnimEvent],
    ) -> Result<StepSummary, AnimError> {
        validate_step_ticks(delta_ticks)?;
        let (frames, loop_mode) = self.validate_for_bank(bank)?;

        let mut stage = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; STACK_EVENT_STAGE];

        let (next_sim, summary) = step_player_pass(
            *self,
            frames,
            loop_mode,
            delta_ticks,
            EventSink::Stage {
                buf: &mut stage,
                cap: out_events.len(),
                count: 0,
            },
        )?;

        if summary.events_emitted <= STACK_EVENT_STAGE {
            for (dst, src) in out_events
                .iter_mut()
                .zip(stage.iter())
                .take(summary.events_emitted)
            {
                *dst = *src;
            }
            *self = next_sim;
            return Ok(summary);
        }

        // More than STACK_EVENT_STAGE events, guaranteed <= out_events.len().
        let (next_sim_direct, summary_direct) = step_player_pass(
            *self,
            frames,
            loop_mode,
            delta_ticks,
            EventSink::Direct {
                out: out_events,
                count: 0,
            },
        )?;
        *self = next_sim_direct;
        Ok(summary_direct)
    }

    /// Active clip ID.
    pub const fn clip_id(&self) -> ClipId {
        self.clip_id
    }

    /// Active frame index within the current clip.
    pub const fn frame_index(&self) -> u16 {
        self.frame_index
    }

    /// Ticks elapsed within the current frame (`< current_frame.duration_ticks`).
    pub const fn ticks_in_frame(&self) -> u16 {
        self.ticks_in_frame
    }

    /// Traversal direction (`+1` forward, `-1` backward for `PingPong`).
    pub const fn direction(&self) -> i8 {
        self.direction
    }

    /// `true` once a [`LoopMode::OnceHold`] clip has reached its terminal held state.
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Completed clip playback cycles (`saturating_add` on `u32::MAX`).
    pub const fn cycle_count(&self) -> u32 {
        self.cycle_count
    }

    /// Speed ratio numerator (`1..=16`).
    pub const fn speed_num(&self) -> u16 {
        self.speed_num
    }

    /// Speed ratio denominator (`1..=16`).
    pub const fn speed_den(&self) -> u16 {
        self.speed_den
    }

    /// Current sub-tick fractional accumulator (`< speed_den`).
    pub const fn speed_accum(&self) -> u32 {
        self.speed_accum
    }

    fn validate_for_bank<'b>(
        &self,
        bank: &'b AnimBank,
    ) -> Result<(&'b [AnimFrame], LoopMode), AnimError> {
        let entry = bank.clip_entry(self.clip_id)?;
        let frames = bank.clip_frames(self.clip_id)?;
        let frame = frames
            .get(usize::from(self.frame_index))
            .ok_or(AnimError::InvalidFrameIndex)?;
        validate_frame_duration(frame.duration_ticks)?;
        if self.ticks_in_frame >= frame.duration_ticks {
            return Err(AnimError::InvalidPlayerState);
        }
        if self.direction != 1 && self.direction != -1 {
            return Err(AnimError::InvalidPlayerState);
        }
        validate_speed_ratio(self.speed_num, self.speed_den)?;
        if self.speed_accum >= u32::from(self.speed_den) {
            return Err(AnimError::InvalidPlayerState);
        }
        if self.finished
            && (entry.loop_mode != LoopMode::OnceHold
                || usize::from(self.frame_index) + 1 != frames.len()
                || self.ticks_in_frame != 0)
        {
            return Err(AnimError::InvalidPlayerState);
        }
        Ok((frames, entry.loop_mode))
    }
}

enum EventSink<'a> {
    Stage {
        buf: &'a mut [AnimEvent; STACK_EVENT_STAGE],
        cap: usize,
        count: usize,
    },
    Direct {
        out: &'a mut [AnimEvent],
        count: usize,
    },
}

impl EventSink<'_> {
    fn emit(&mut self, ev: AnimEvent) -> Result<(), AnimError> {
        match self {
            Self::Stage { buf, cap, count } => {
                if *count >= *cap {
                    return Err(AnimError::EventBufferTooSmall);
                }
                if let Some(slot) = buf.get_mut(*count) {
                    *slot = ev;
                }
                *count = count.checked_add(1).ok_or(AnimError::ArithmeticOverflow)?;
                Ok(())
            }
            Self::Direct { out, count } => {
                let slot = out.get_mut(*count).ok_or(AnimError::EventBufferTooSmall)?;
                *slot = ev;
                *count = count.checked_add(1).ok_or(AnimError::ArithmeticOverflow)?;
                Ok(())
            }
        }
    }

    const fn count(&self) -> usize {
        match self {
            Self::Stage { count, .. } | Self::Direct { count, .. } => *count,
        }
    }
}

fn step_player_pass(
    mut sim: AnimPlayer,
    frames: &[AnimFrame],
    loop_mode: LoopMode,
    delta_ticks: u32,
    mut sink: EventSink<'_>,
) -> Result<(AnimPlayer, StepSummary), AnimError> {
    let mut anim_ticks_advanced = 0_u32;
    let mut frame_transitions = 0_u32;

    if !sim.paused && !sim.finished {
        for tick_offset in 0..delta_ticks {
            if sim.finished {
                break;
            }
            let added = sim
                .speed_accum
                .checked_add(u32::from(sim.speed_num))
                .ok_or(AnimError::ArithmeticOverflow)?;
            let den = u32::from(sim.speed_den);
            let step_anim_ticks = added / den;
            sim.speed_accum = added % den;

            for _ in 0..step_anim_ticks {
                if sim.finished {
                    break;
                }
                anim_ticks_advanced = anim_ticks_advanced
                    .checked_add(1)
                    .ok_or(AnimError::ArithmeticOverflow)?;
                let entered = advance_one_anim_tick(&mut sim, frames, loop_mode)?;
                if entered {
                    frame_transitions = frame_transitions
                        .checked_add(1)
                        .ok_or(AnimError::ArithmeticOverflow)?;
                    let current = frames
                        .get(usize::from(sim.frame_index))
                        .ok_or(AnimError::InvalidFrameIndex)?;
                    if current.event_tag != NO_EVENT_TAG {
                        sink.emit(AnimEvent {
                            clip_id: sim.clip_id,
                            frame_index: sim.frame_index,
                            event_tag: current.event_tag,
                            tick_offset,
                        })?;
                    }
                }
            }
        }
    }

    let final_frame = frames
        .get(usize::from(sim.frame_index))
        .ok_or(AnimError::InvalidFrameIndex)?;
    let summary = StepSummary {
        clip_id: sim.clip_id,
        frame_index: sim.frame_index,
        sprite_tile: final_frame.sprite_tile,
        sim_ticks: delta_ticks,
        anim_ticks_advanced,
        frame_transitions,
        events_emitted: sink.count(),
        cycle_count: sim.cycle_count,
        finished: sim.finished,
    };
    Ok((sim, summary))
}

/// Advances one animation tick and returns `true` if a frame entry occurred.
fn advance_one_anim_tick(
    sim: &mut AnimPlayer,
    frames: &[AnimFrame],
    loop_mode: LoopMode,
) -> Result<bool, AnimError> {
    let n = frames.len();
    let idx = usize::from(sim.frame_index);
    let current = frames.get(idx).ok_or(AnimError::InvalidFrameIndex)?;
    let next_tick = sim
        .ticks_in_frame
        .checked_add(1)
        .ok_or(AnimError::ArithmeticOverflow)?;

    if next_tick < current.duration_ticks {
        sim.ticks_in_frame = next_tick;
        return Ok(false);
    }

    // Current frame completed: transition according to LoopMode.
    sim.ticks_in_frame = 0;

    match loop_mode {
        LoopMode::OnceHold => {
            if idx + 1 < n {
                sim.frame_index =
                    u16::try_from(idx + 1).map_err(|_| AnimError::InvalidFrameIndex)?;
                Ok(true)
            } else {
                // Hold at the final frame; do not re-emit entry event.
                sim.finished = true;
                sim.cycle_count = sim.cycle_count.saturating_add(1);
                Ok(false)
            }
        }
        LoopMode::Loop => {
            if idx + 1 < n {
                sim.frame_index =
                    u16::try_from(idx + 1).map_err(|_| AnimError::InvalidFrameIndex)?;
            } else {
                sim.frame_index = 0;
                sim.cycle_count = sim.cycle_count.saturating_add(1);
            }
            Ok(true)
        }
        LoopMode::PingPong => {
            if n == 1 {
                sim.frame_index = 0;
                sim.direction = 1;
                sim.cycle_count = sim.cycle_count.saturating_add(1);
                return Ok(true);
            }

            if sim.direction > 0 {
                if idx + 1 < n {
                    let next_idx = idx + 1;
                    sim.frame_index =
                        u16::try_from(next_idx).map_err(|_| AnimError::InvalidFrameIndex)?;
                    if next_idx == n - 1 {
                        sim.direction = -1;
                    }
                } else {
                    // Defensive bounce if positioned at n - 1 with +1 direction.
                    let next_idx = idx - 1;
                    sim.direction = -1;
                    sim.frame_index =
                        u16::try_from(next_idx).map_err(|_| AnimError::InvalidFrameIndex)?;
                    if next_idx == 0 {
                        sim.direction = 1;
                        sim.cycle_count = sim.cycle_count.saturating_add(1);
                    }
                }
            } else if idx > 0 {
                let next_idx = idx - 1;
                sim.frame_index =
                    u16::try_from(next_idx).map_err(|_| AnimError::InvalidFrameIndex)?;
                if next_idx == 0 {
                    sim.direction = 1;
                    sim.cycle_count = sim.cycle_count.saturating_add(1);
                }
            } else {
                // Defensive bounce if positioned at 0 with -1 direction.
                let next_idx = idx + 1;
                sim.direction = 1;
                sim.frame_index =
                    u16::try_from(next_idx).map_err(|_| AnimError::InvalidFrameIndex)?;
                if next_idx == n - 1 {
                    sim.direction = -1;
                }
            }
            Ok(true)
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic Sprite Animation State Machine
// ---------------------------------------------------------------------------

/// Definition of a state in [`AnimStateMachine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct AnimStateSpec {
    /// Default clip played when entering or auto-transitioning into this state.
    pub clip_id: ClipId,
    /// Optional automatic target state when a [`LoopMode::OnceHold`] clip finishes.
    pub on_finish_state: Option<StateId>,
}

impl AnimStateSpec {
    /// Constructs an [`AnimStateSpec`].
    pub const fn new(clip_id: ClipId, on_finish_state: Option<StateId>) -> Self {
        Self {
            clip_id,
            on_finish_state,
        }
    }
}

/// Transition rule mapping `(from_state, trigger_id) -> (to_state, clip_id, restart_if_same)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct AnimTransition {
    /// Source state required for this rule to match.
    pub from_state: StateId,
    /// Trigger identifier evaluated by [`AnimStateMachine::trigger`].
    pub trigger_id: TriggerId,
    /// Destination state entered when triggered.
    pub to_state: StateId,
    /// Clip played in `to_state`.
    pub clip_id: ClipId,
    /// Passed to [`AnimPlayer::play`] when `clip_id == player.clip_id()`.
    pub restart_if_same: bool,
}

/// Result of evaluating [`AnimStateMachine::trigger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TriggerOutcome {
    /// `true` if a `(current_state, trigger_id)` rule matched.
    pub transitioned: bool,
    /// Active state after evaluation.
    pub state: StateId,
    /// Frame-0 entry event emitted by the destination clip, if any.
    pub event: Option<AnimEvent>,
}

/// Fixed-capacity (`<= 64` states, `<= 256` transitions) deterministic 2D sprite
/// animation finite state machine with zero hot-path heap allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnimStateMachine {
    states: [AnimStateSpec; MAX_STATES],
    state_count: u16,
    transitions: [AnimTransition; MAX_TRANSITIONS],
    transition_count: u16,
    current_state: StateId,
}

impl AnimStateMachine {
    /// Constructs a validated [`AnimStateMachine`] with zero heap allocations.
    pub fn new(
        bank: &AnimBank,
        states: &[AnimStateSpec],
        initial_state: StateId,
    ) -> Result<Self, AnimError> {
        validate_state_count(states.len())?;
        if usize::from(initial_state) >= states.len() {
            return Err(AnimError::InvalidStateId);
        }

        let mut fixed_states = [AnimStateSpec::default(); MAX_STATES];
        for (dst, src) in fixed_states.iter_mut().zip(states.iter()) {
            let _ = bank.clip_frames(src.clip_id)?;
            if let Some(next) = src.on_finish_state {
                if usize::from(next) >= states.len() {
                    return Err(AnimError::InvalidStateId);
                }
            }
            *dst = *src;
        }

        let state_count = u16::try_from(states.len()).map_err(|_| AnimError::TooManyStates)?;
        Ok(Self {
            states: fixed_states,
            state_count,
            transitions: [AnimTransition::default(); MAX_TRANSITIONS],
            transition_count: 0,
            current_state: initial_state,
        })
    }

    /// Registers a transition rule sorted by `(from_state, trigger_id)`.
    ///
    /// Rejects out-of-bounds states/clips, full tables (`> 256`), and duplicate
    /// `(from_state, trigger_id)` keys with atomic rollback.
    pub fn add_transition(
        &mut self,
        bank: &AnimBank,
        from_state: StateId,
        trigger_id: TriggerId,
        to_state: StateId,
        clip_id: ClipId,
        restart_if_same: bool,
    ) -> Result<(), AnimError> {
        if usize::from(from_state) >= usize::from(self.state_count)
            || usize::from(to_state) >= usize::from(self.state_count)
        {
            return Err(AnimError::InvalidStateId);
        }
        let _ = bank.clip_frames(clip_id)?;

        let count = usize::from(self.transition_count);
        let key = (from_state, trigger_id);
        let active = &self.transitions[..count];
        let insert_at = match active.binary_search_by_key(&key, |t| (t.from_state, t.trigger_id)) {
            Ok(_) => return Err(AnimError::DuplicateTransition),
            Err(pos) => pos,
        };

        let next_count = count.checked_add(1).ok_or(AnimError::ArithmeticOverflow)?;
        validate_transition_count(next_count)?;

        // Shift right from the end without indexed range loops (Clippy clean).
        self.transitions
            .copy_within(insert_at..count, insert_at + 1);
        self.transitions[insert_at] = AnimTransition {
            from_state,
            trigger_id,
            to_state,
            clip_id,
            restart_if_same,
        };
        self.transition_count =
            u16::try_from(next_count).map_err(|_| AnimError::TooManyTransitions)?;
        Ok(())
    }

    /// Creates an [`AnimPlayer`] synchronized to `self.current_state()`'s default clip.
    pub fn sync_player(&self, bank: &AnimBank) -> Result<AnimPlayer, AnimError> {
        self.validate_against_bank(bank)?;
        let spec = self
            .states
            .get(usize::from(self.current_state))
            .ok_or(AnimError::InvalidStateId)?;
        AnimPlayer::new(bank, spec.clip_id)
    }

    /// Evaluates `(current_state, trigger_id)` deterministically with zero allocations.
    ///
    /// If no rule matches `(current_state, trigger_id)`, returns
    /// `Ok(TriggerOutcome { transitioned: false, state: current_state, event: None })`.
    pub fn trigger(
        &mut self,
        player: &mut AnimPlayer,
        bank: &AnimBank,
        trigger_id: TriggerId,
    ) -> Result<TriggerOutcome, AnimError> {
        self.validate_against_bank(bank)?;
        let _ = player.validate_for_bank(bank)?;

        let active = &self.transitions[..usize::from(self.transition_count)];
        let key = (self.current_state, trigger_id);
        let Ok(idx) = active.binary_search_by_key(&key, |t| (t.from_state, t.trigger_id)) else {
            return Ok(TriggerOutcome {
                transitioned: false,
                state: self.current_state,
                event: None,
            });
        };

        let rule = active[idx];
        let mut next_player = *player;
        let event = next_player.play(bank, rule.clip_id, rule.restart_if_same)?;
        self.current_state = rule.to_state;
        *player = next_player;
        Ok(TriggerOutcome {
            transitioned: true,
            state: rule.to_state,
            event,
        })
    }

    /// Steps `player` by `delta_ticks` (`<= MAX_STEP_TICKS`), applying `on_finish_state`
    /// auto-transitions immediately at tick boundaries with zero heap allocations.
    ///
    /// Stepping `a` ticks then `b` ticks yields bit-identical state and event tags
    /// to stepping `a + b` ticks in one call. Atomic rollback on any error leaves
    /// `self`, `player`, and `out_events` completely unchanged.
    pub fn step_with_auto_transition(
        &mut self,
        player: &mut AnimPlayer,
        bank: &AnimBank,
        delta_ticks: u32,
        out_events: &mut [AnimEvent],
    ) -> Result<StepSummary, AnimError> {
        validate_step_ticks(delta_ticks)?;
        self.validate_against_bank(bank)?;
        let _ = player.validate_for_bank(bank)?;

        let mut stage = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; STACK_EVENT_STAGE];

        let (next_sm, next_player, summary) = step_sm_pass(
            *self,
            *player,
            bank,
            delta_ticks,
            EventSink::Stage {
                buf: &mut stage,
                cap: out_events.len(),
                count: 0,
            },
        )?;

        if summary.events_emitted <= STACK_EVENT_STAGE {
            for (dst, src) in out_events
                .iter_mut()
                .zip(stage.iter())
                .take(summary.events_emitted)
            {
                *dst = *src;
            }
            *self = next_sm;
            *player = next_player;
            return Ok(summary);
        }

        let (next_sm_direct, next_player_direct, summary_direct) = step_sm_pass(
            *self,
            *player,
            bank,
            delta_ticks,
            EventSink::Direct {
                out: out_events,
                count: 0,
            },
        )?;
        *self = next_sm_direct;
        *player = next_player_direct;
        Ok(summary_direct)
    }

    /// Returns the active [`StateId`].
    pub const fn current_state(&self) -> StateId {
        self.current_state
    }

    /// Returns the number of configured states (`1..=MAX_STATES`).
    pub fn state_count(&self) -> usize {
        usize::from(self.state_count)
    }

    /// Returns the number of registered transition rules (`<= MAX_TRANSITIONS`).
    pub fn transition_count(&self) -> usize {
        usize::from(self.transition_count)
    }

    /// Returns the [`AnimStateSpec`] for `state`.
    pub fn state_spec(&self, state: StateId) -> Result<AnimStateSpec, AnimError> {
        if usize::from(state) >= usize::from(self.state_count) {
            return Err(AnimError::InvalidStateId);
        }
        self.states
            .get(usize::from(state))
            .copied()
            .ok_or(AnimError::InvalidStateId)
    }

    /// Returns the sorted slice of active [`AnimTransition`] rules.
    pub fn transitions(&self) -> &[AnimTransition] {
        &self.transitions[..usize::from(self.transition_count)]
    }

    fn validate_against_bank(&self, bank: &AnimBank) -> Result<(), AnimError> {
        let sc = usize::from(self.state_count);
        validate_state_count(sc)?;
        if usize::from(self.current_state) >= sc {
            return Err(AnimError::InvalidStateId);
        }
        let tc = usize::from(self.transition_count);
        validate_transition_count(tc)?;

        for spec in self.states.iter().take(sc) {
            let _ = bank.clip_frames(spec.clip_id)?;
            if let Some(next) = spec.on_finish_state {
                if usize::from(next) >= sc {
                    return Err(AnimError::InvalidStateId);
                }
            }
        }
        for rule in self.transitions.iter().take(tc) {
            if usize::from(rule.from_state) >= sc || usize::from(rule.to_state) >= sc {
                return Err(AnimError::InvalidStateId);
            }
            let _ = bank.clip_frames(rule.clip_id)?;
        }
        Ok(())
    }
}

fn step_sm_pass(
    mut sm: AnimStateMachine,
    mut player: AnimPlayer,
    bank: &AnimBank,
    delta_ticks: u32,
    mut sink: EventSink<'_>,
) -> Result<(AnimStateMachine, AnimPlayer, StepSummary), AnimError> {
    let mut anim_ticks_advanced = 0_u32;
    let mut frame_transitions = 0_u32;

    if !player.paused {
        for tick_offset in 0..delta_ticks {
            if !player.finished {
                let (frames, loop_mode) = player.validate_for_bank(bank)?;
                let added = player
                    .speed_accum
                    .checked_add(u32::from(player.speed_num))
                    .ok_or(AnimError::ArithmeticOverflow)?;
                let den = u32::from(player.speed_den);
                let step_anim_ticks = added / den;
                player.speed_accum = added % den;

                for _ in 0..step_anim_ticks {
                    if player.finished {
                        break;
                    }
                    anim_ticks_advanced = anim_ticks_advanced
                        .checked_add(1)
                        .ok_or(AnimError::ArithmeticOverflow)?;
                    let entered = advance_one_anim_tick(&mut player, frames, loop_mode)?;
                    if entered {
                        frame_transitions = frame_transitions
                            .checked_add(1)
                            .ok_or(AnimError::ArithmeticOverflow)?;
                        let current = frames
                            .get(usize::from(player.frame_index))
                            .ok_or(AnimError::InvalidFrameIndex)?;
                        if current.event_tag != NO_EVENT_TAG {
                            sink.emit(AnimEvent {
                                clip_id: player.clip_id,
                                frame_index: player.frame_index,
                                event_tag: current.event_tag,
                                tick_offset,
                            })?;
                        }
                    }
                }
            }

            if player.finished {
                let spec = sm
                    .states
                    .get(usize::from(sm.current_state))
                    .copied()
                    .ok_or(AnimError::InvalidStateId)?;
                if let Some(next_state) = spec.on_finish_state {
                    let next_spec = sm
                        .states
                        .get(usize::from(next_state))
                        .copied()
                        .ok_or(AnimError::InvalidStateId)?;
                    let saved_accum = player.speed_accum;
                    let entry_ev = player.play(bank, next_spec.clip_id, true)?;
                    player.speed_accum = saved_accum;
                    sm.current_state = next_state;
                    frame_transitions = frame_transitions
                        .checked_add(1)
                        .ok_or(AnimError::ArithmeticOverflow)?;
                    if let Some(mut ev) = entry_ev {
                        ev.tick_offset = tick_offset;
                        sink.emit(ev)?;
                    }
                }
            }
        }
    }

    let final_frame = player.current_frame(bank)?;
    let summary = StepSummary {
        clip_id: player.clip_id,
        frame_index: player.frame_index,
        sprite_tile: final_frame.sprite_tile,
        sim_ticks: delta_ticks,
        anim_ticks_advanced,
        frame_transitions,
        events_emitted: sink.count(),
        cycle_count: player.cycle_count,
        finished: player.finished,
    };
    Ok((sm, player, summary))
}
