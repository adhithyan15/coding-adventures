//! # Game Rollback Net (`GBL-052` / `ITEM-34`)
//!
//! Pure Tier 0 (`"capabilities": []`), 100% pure-integer, `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, zero-allocation-hot-loop deterministic bounded rollback,
//! input-prediction state machine, and `GRB1` desync checksum codec built strictly over
//! [`game_replay_checkpoint`] (`GBL-051`), [`game_input_frame`] (`GBL-050`), and
//! [`coding_adventures_sha256`].
//!
//! ## 1. Architecture & Data Flow
//!
//! ```text
//!  submit_local_input(p, frame) ──► target = current_tick + input_delay_frames
//!                                         │
//!  receive_remote_input(p, t, f) ─────────┼──► InputRing [current_tick - W .. current_tick + W + SLACK]
//!                                         │      ├─ reject InvalidPlayer / InvalidAxisValue
//!                                         │      ├─ reject FrameTooOld (< current_tick - W)
//!                                         │      ├─ reject FrameTooFarAhead (> current_tick + W + SLACK)
//!                                         │      └─ reject ConflictingConfirmedInput (equivocation)
//!                                         │
//!  predict_input(p, t) ───────────────────┘  (repeat last confirmed input <= t, else neutral)
//!
//!  step_with_sim(&mut sim):
//!    ├─ if pending_rollback_tick == Some(dirty):
//!    │     CheckpointStore::load_latest_at_or_before_into(dirty)  [SHA-256 verified, 0 alloc]
//!    │     sim.load_state(...)
//!    │     resimulate <= max_resim_steps_per_tick (<= max_rollback_frames) ticks [0 alloc]
//!    └─ advance current_tick by 1 tick & seal post-state checkpoint [SHA-256, 0 alloc]
//!
//!  SyncChecksum (GRB1 v1, 79 B LE) ──► verify_peer_checksum(local_digest, peer_packet)
//! ```
//!
//! ## 2. `GRB1` Wire Format (79 bytes, fixed little-endian)
//!
//! | Offset | Size | Field | Validation |
//! |--------|------|-------|------------|
//! | 0..4   | 4    | `magic` | Must equal `b"GRB1"` |
//! | 4..6   | 2    | `version` | Must equal `1` (`u16` LE) |
//! | 6..14  | 8    | `tick` | Simulation tick (`u64` LE) |
//! | 14..15 | 1    | `player_mask` | Non-zero bitmask within `1..=0x0F` |
//! | 15..47 | 32   | `state_sha256` | SHA-256 digest of state snapshot |
//! | 47..79 | 32   | `packet_sha256` | `SHA-256(bytes[0..47])` verified first in constant time |
//!
//! ## 3. Anti-Amplification & Resource Bounds (`CWE-400` / `CWE-835` / `CWE-190`)
//!
//! - `player_count` is bounded to `1..=MAX_PLAYERS` (`4`).
//! - `max_rollback_frames` is bounded to `1..=MAX_ROLLBACK_WINDOW` (`16`).
//! - `input_delay_frames` is bounded to `0..=MAX_INPUT_DELAY` (`8`).
//! - `max_state_bytes` is bounded to `1..=MAX_STATE_BYTES` (`65_536`, 64 KiB).
//! - `max_resim_steps_per_tick` is bounded to `1..=max_rollback_frames`, guaranteeing a hostile
//!   remote peer can never amplify per-tick work beyond `max_rollback_frames` resimulation steps.
//! - All input rings, checkpoint rings, and scratch buffers are pre-allocated at
//!   [`RollbackSession::new`], so every hot-path method performs **0 B** of heap allocation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use game_input_frame::{ActionFrame, PlayerId, AXIS_SLOT_COUNT};
use game_replay_checkpoint::{
    hash_bytes_sha256, validate_axis_level, verify_desync, CheckpointStore, ReplayError,
    ReplayFrame,
};

/// Generated pure capability witness module (`CAP001` / `VER23`).
#[allow(dead_code)]
pub mod capabilities;
pub use capabilities::PureCapabilities;

/// Maximum number of players supported by a rollback session (`1..=4`).
pub const MAX_PLAYERS: u8 = 4;

/// Maximum rollback window depth in frames (`1..=16`).
pub const MAX_ROLLBACK_WINDOW: usize = 16;

/// Maximum local input delay in frames (`0..=8`).
pub const MAX_INPUT_DELAY: usize = 8;

/// Maximum serialized simulation snapshot size in bytes (`64 KiB`).
pub const MAX_STATE_BYTES: usize = 65_536;

/// Maximum slack ahead of `current_tick + max_rollback_frames` accepted for remote inputs (`16`).
pub const MAX_FUTURE_SLACK: u64 = 16;

/// Fixed per-player input ring capacity (`64 >= 2 * MAX_ROLLBACK_WINDOW + MAX_FUTURE_SLACK + 1 = 49`).
pub const INPUT_RING_CAPACITY: usize = 64;

/// Number of signed 16-bit axis slots per frame, matching `game-input-frame` v1 (`16`).
pub const AXIS_COUNT: usize = AXIS_SLOT_COUNT;

/// Minimum valid signed axis level (`-32767`, matching `game-input-frame` v1).
pub const MIN_AXIS_VALUE: i16 = -32_767;

/// Maximum valid signed axis level (`32767`, matching `game-input-frame` v1).
pub const MAX_AXIS_VALUE: i16 = 32_767;

/// Byte length of a FIPS 180-4 SHA-256 digest (`32` bytes).
pub const DIGEST_BYTES: usize = 32;

/// Four-byte magic prefix identifying `GRB1` sync checksum packets.
pub const SYNC_PACKET_MAGIC: [u8; 4] = *b"GRB1";

/// Current `GRB1` sync checksum wire format version (`1`).
pub const SYNC_PACKET_VERSION: u16 = 1;

/// Byte length of the signed payload inside a `GRB1` sync checksum packet (`47` bytes).
pub const SYNC_PACKET_PAYLOAD_BYTES: usize = 47;

/// Total fixed wire size of a `GRB1` sync checksum packet (`79` bytes).
pub const SYNC_PACKET_WIRE_BYTES: usize = SYNC_PACKET_PAYLOAD_BYTES + DIGEST_BYTES;

/// Stable, copyable error codes returned by `game-rollback-net` operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RollbackError {
    /// `player_count` is zero or exceeds `MAX_PLAYERS` (`4`).
    InvalidPlayerCount,
    /// `max_rollback_frames` is zero or exceeds `MAX_ROLLBACK_WINDOW` (`16`).
    InvalidRollbackWindow,
    /// `input_delay_frames` exceeds `MAX_INPUT_DELAY` (`8`).
    InvalidInputDelay,
    /// `max_state_bytes` is zero or exceeds `MAX_STATE_BYTES` (`65_536`).
    InvalidStateSize,
    /// `max_resim_steps_per_tick` is zero or exceeds `max_rollback_frames`.
    InvalidResimLimit,
    /// Player index is greater than or equal to configured `player_count`.
    InvalidPlayer,
    /// `GRB1` player bitmask is zero or references players beyond `MAX_PLAYERS`.
    InvalidPlayerMask,
    /// An axis value was outside `-32767..=32767` (`-32768` is invalid).
    InvalidAxisValue,
    /// Remote input tick is older than `current_tick.saturating_sub(max_rollback_frames)`.
    FrameTooOld,
    /// Remote input tick exceeds `current_tick + max_rollback_frames + MAX_FUTURE_SLACK`.
    FrameTooFarAhead,
    /// Conflicting input received for an already-confirmed `(player, tick)` (equivocation).
    ConflictingConfirmedInput,
    /// Tick arithmetic would overflow `u64::MAX`.
    TickOverflow,
    /// Forward `advance_frame` attempted while a misprediction rollback is still pending.
    PendingRollback,
    /// Required rollback checkpoint tick was missing or failed SHA-256 verification.
    MissingCheckpoint,
    /// Serialized simulation state exceeded `config.max_state_bytes`.
    StateTooLarge,
    /// Caller-supplied destination buffer is smaller than required.
    BufferTooSmall,
    /// `GRB1` packet magic did not equal `b"GRB1"`.
    InvalidMagic,
    /// `GRB1` packet version is not `1`.
    UnsupportedVersion,
    /// `GRB1` packet slice is shorter than `SYNC_PACKET_WIRE_BYTES` (`79` bytes).
    TruncatedPacket,
    /// `GRB1` packet slice is longer than `SYNC_PACKET_WIRE_BYTES` (`79` bytes).
    TrailingBytes,
    /// `GRB1` trailing packet SHA-256 failed constant-time verification (`CWE-345`).
    ChecksumMismatch,
    /// Peer state SHA-256 digest diverged from the local state digest.
    DesyncDetected,
    /// Underlying `game-replay-checkpoint` operation failed.
    ReplayCheckpointError,
}

impl fmt::Display for RollbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidPlayerCount => "player_count must be in 1..=MAX_PLAYERS",
            Self::InvalidRollbackWindow => "max_rollback_frames must be in 1..=MAX_ROLLBACK_WINDOW",
            Self::InvalidInputDelay => "input_delay_frames must be in 0..=MAX_INPUT_DELAY",
            Self::InvalidStateSize => "max_state_bytes must be in 1..=MAX_STATE_BYTES",
            Self::InvalidResimLimit => {
                "max_resim_steps_per_tick must be in 1..=max_rollback_frames"
            }
            Self::InvalidPlayer => "player index is out of range for session",
            Self::InvalidPlayerMask => "player_mask must be non-zero within bits 0..MAX_PLAYERS",
            Self::InvalidAxisValue => "axis level must be in -32767..=32767",
            Self::FrameTooOld => "input tick falls behind bounded rollback window",
            Self::FrameTooFarAhead => "input tick exceeds bounded future slack",
            Self::ConflictingConfirmedInput => {
                "conflicting input submitted for already-confirmed (player, tick)"
            }
            Self::TickOverflow => "tick arithmetic would overflow u64::MAX",
            Self::PendingRollback => "cannot advance frame while a rollback is pending",
            Self::MissingCheckpoint => "required rollback checkpoint missing or corrupt",
            Self::StateTooLarge => "serialized state exceeds max_state_bytes",
            Self::BufferTooSmall => "destination buffer is smaller than required size",
            Self::InvalidMagic => "invalid sync packet magic (expected GRB1)",
            Self::UnsupportedVersion => "unsupported sync packet version (expected 1)",
            Self::TruncatedPacket => "sync packet is shorter than 79 bytes",
            Self::TrailingBytes => "sync packet has trailing bytes beyond 79 bytes",
            Self::ChecksumMismatch => "sync packet SHA-256 checksum mismatch",
            Self::DesyncDetected => "peer state digest mismatch (desync detected)",
            Self::ReplayCheckpointError => "replay checkpoint store error",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for RollbackError {}

impl From<ReplayError> for RollbackError {
    fn from(err: ReplayError) -> Self {
        match err {
            ReplayError::InvalidAxisValue => Self::InvalidAxisValue,
            ReplayError::BufferTooSmall => Self::BufferTooSmall,
            ReplayError::ChecksumMismatch => Self::ChecksumMismatch,
            ReplayError::DesyncDetected => Self::DesyncDetected,
            ReplayError::CheckpointTooLarge => Self::StateTooLarge,
            ReplayError::CheckpointNotFound | ReplayError::CheckpointCorrupt => {
                Self::MissingCheckpoint
            }
            _ => Self::ReplayCheckpointError,
        }
    }
}

/// Constant-time 32-byte digest comparison returning `true` iff all bytes match.
#[inline]
fn constant_time_eq_32(lhs: &[u8; DIGEST_BYTES], rhs: &[u8; DIGEST_BYTES]) -> bool {
    let mut diff = 0_u8;
    for (&a, &b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Validates `player_count` against `1..=MAX_PLAYERS` (`4`), matching the Warrant model.
pub fn validate_player_count(player_count: u8) -> Result<(), RollbackError> {
    if player_count == 0 || player_count > MAX_PLAYERS {
        return Err(RollbackError::InvalidPlayerCount);
    }
    Ok(())
}

/// Validates `max_rollback_frames` against `1..=MAX_ROLLBACK_WINDOW` (`16`), matching Warrant.
pub fn validate_rollback_window(max_rollback_frames: usize) -> Result<(), RollbackError> {
    if max_rollback_frames == 0 || max_rollback_frames > MAX_ROLLBACK_WINDOW {
        return Err(RollbackError::InvalidRollbackWindow);
    }
    Ok(())
}

/// Validates `input_delay_frames` against `0..=MAX_INPUT_DELAY` (`8`), matching Warrant.
pub fn validate_input_delay(input_delay_frames: usize) -> Result<(), RollbackError> {
    if input_delay_frames > MAX_INPUT_DELAY {
        return Err(RollbackError::InvalidInputDelay);
    }
    Ok(())
}

/// Validates `max_state_bytes` against `1..=MAX_STATE_BYTES` (`65_536`), matching Warrant.
pub fn validate_state_size(max_state_bytes: usize) -> Result<(), RollbackError> {
    if max_state_bytes == 0 || max_state_bytes > MAX_STATE_BYTES {
        return Err(RollbackError::InvalidStateSize);
    }
    Ok(())
}

/// Validates `max_resim_steps_per_tick` against `1..=max_rollback_frames`, matching Warrant.
pub fn validate_resim_limit(
    max_resim_steps_per_tick: usize,
    max_rollback_frames: usize,
) -> Result<(), RollbackError> {
    validate_rollback_window(max_rollback_frames)?;
    if max_resim_steps_per_tick == 0 || max_resim_steps_per_tick > max_rollback_frames {
        return Err(RollbackError::InvalidResimLimit);
    }
    Ok(())
}

/// Validates a remote input `tick` against `[current_tick - W, current_tick + W + MAX_FUTURE_SLACK]`.
///
/// Uses saturating arithmetic so ticks near `0` or `u64::MAX` never underflow or wrap (`CWE-190`).
pub fn validate_receive_tick(
    tick: u64,
    current_tick: u64,
    max_rollback_frames: usize,
) -> Result<(), RollbackError> {
    validate_rollback_window(max_rollback_frames)?;
    let window = max_rollback_frames as u64;
    let min_tick = current_tick.saturating_sub(window);
    if tick < min_tick {
        return Err(RollbackError::FrameTooOld);
    }
    let max_tick = current_tick
        .saturating_add(window)
        .saturating_add(MAX_FUTURE_SLACK);
    if tick > max_tick {
        return Err(RollbackError::FrameTooFarAhead);
    }
    Ok(())
}

/// Validates a `GRB1` player bitmask against `1..=((1 << MAX_PLAYERS) - 1)` (`1..=15`).
pub fn validate_player_mask(player_mask: u8) -> Result<(), RollbackError> {
    let all_mask = ((1_u16 << MAX_PLAYERS) - 1) as u8;
    if player_mask == 0 || (player_mask & !all_mask) != 0 {
        return Err(RollbackError::InvalidPlayerMask);
    }
    Ok(())
}

/// Validates a `GRB1` wire packet byte length against exact `SYNC_PACKET_WIRE_BYTES` (`79`).
pub fn validate_sync_packet_len(byte_len: usize) -> Result<(), RollbackError> {
    if byte_len < SYNC_PACKET_WIRE_BYTES {
        return Err(RollbackError::TruncatedPacket);
    }
    if byte_len > SYNC_PACKET_WIRE_BYTES {
        return Err(RollbackError::TrailingBytes);
    }
    Ok(())
}

/// Canonical per-player input snapshot stored in rollback ring buffers.
///
/// Matches [`game_input_frame`]'s 64-button held mask and 16 signed absolute axes
/// (`-32767..=32767`). Implements `Copy` so per-player ring storage executes with
/// zero heap allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputFrame {
    /// 64-bit held-button level bitmask.
    pub buttons_mask: u64,
    /// 16 signed absolute axis levels (`-32767..=32767`).
    pub axes: [i16; AXIS_COUNT],
}

impl Default for InputFrame {
    #[inline]
    fn default() -> Self {
        Self::neutral()
    }
}

impl InputFrame {
    /// Returns the neutral (all buttons released, all axes centered at `0`) input frame.
    #[inline]
    pub const fn neutral() -> Self {
        Self {
            buttons_mask: 0,
            axes: [0; AXIS_COUNT],
        }
    }

    /// Constructs and validates an [`InputFrame`] against `-32767..=32767` axis bounds.
    pub fn new(buttons_mask: u64, axes: [i16; AXIS_COUNT]) -> Result<Self, RollbackError> {
        let frame = Self { buttons_mask, axes };
        frame.validate()?;
        Ok(frame)
    }

    /// Validates all 16 axis slots against `MIN_AXIS_VALUE..=MAX_AXIS_VALUE`.
    pub fn validate(&self) -> Result<(), RollbackError> {
        for &axis in &self.axes {
            validate_axis_level(axis)?;
        }
        Ok(())
    }

    /// Converts a reduced [`game_input_frame::ActionFrame`] into a validated [`InputFrame`].
    pub fn from_action_frame(frame: &ActionFrame) -> Result<Self, RollbackError> {
        Self::new(frame.held_buttons, frame.axes)
    }

    /// Converts a [`game_replay_checkpoint::ReplayFrame`] into a validated [`InputFrame`].
    pub fn from_replay_frame(frame: &ReplayFrame) -> Result<Self, RollbackError> {
        Self::new(frame.buttons_mask, frame.axes)
    }

    /// Converts this input back into a [`game_input_frame::ActionFrame`].
    pub fn to_action_frame(
        &self,
        player_id: PlayerId,
        tick: u64,
        pressed_buttons: u64,
        released_buttons: u64,
    ) -> Result<ActionFrame, RollbackError> {
        self.validate()?;
        Ok(ActionFrame {
            player_id,
            tick,
            held_buttons: self.buttons_mask,
            pressed_buttons,
            released_buttons,
            axes: self.axes,
        })
    }

    /// Converts this input into a validated [`game_replay_checkpoint::ReplayFrame`].
    pub fn to_replay_frame(
        &self,
        tick: u64,
        player_id: u32,
        state_digest_sha256: Option<[u8; DIGEST_BYTES]>,
    ) -> Result<ReplayFrame, RollbackError> {
        ReplayFrame::new(
            tick,
            player_id,
            self.buttons_mask,
            self.axes,
            state_digest_sha256,
        )
        .map_err(RollbackError::from)
    }
}

/// Validated configuration bounds for a [`RollbackSession`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RollbackConfig {
    /// Number of players in the session (`1..=MAX_PLAYERS`).
    pub player_count: u8,
    /// Maximum frames the session may roll back (`1..=MAX_ROLLBACK_WINDOW`).
    pub max_rollback_frames: usize,
    /// Local input delay in frames (`0..=MAX_INPUT_DELAY`).
    pub input_delay_frames: usize,
    /// Maximum serialized simulation snapshot size in bytes (`1..=MAX_STATE_BYTES`).
    pub max_state_bytes: usize,
    /// Maximum resimulation steps allowed per tick (`1..=max_rollback_frames`).
    pub max_resim_steps_per_tick: usize,
}

impl RollbackConfig {
    /// Constructs and validates a [`RollbackConfig`] against all hard safety bounds.
    pub fn new(
        player_count: u8,
        max_rollback_frames: usize,
        input_delay_frames: usize,
        max_state_bytes: usize,
        max_resim_steps_per_tick: usize,
    ) -> Result<Self, RollbackError> {
        let cfg = Self {
            player_count,
            max_rollback_frames,
            input_delay_frames,
            max_state_bytes,
            max_resim_steps_per_tick,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Validates all configuration bounds against hard limits.
    pub fn validate(&self) -> Result<(), RollbackError> {
        validate_player_count(self.player_count)?;
        validate_rollback_window(self.max_rollback_frames)?;
        validate_input_delay(self.input_delay_frames)?;
        validate_state_size(self.max_state_bytes)?;
        validate_resim_limit(self.max_resim_steps_per_tick, self.max_rollback_frames)?;
        Ok(())
    }

    /// Returns the bitmask covering active player indices `0..player_count`.
    #[inline]
    pub const fn active_player_mask(&self) -> u8 {
        ((1_u16 << self.player_count) - 1) as u8
    }
}

/// Deterministic simulation interface driven by [`RollbackSession::step_with_sim`].
pub trait RollbackSim {
    /// Serializes deterministic simulation state into `out`, returning written byte count.
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError>;

    /// Restores deterministic simulation state from `bytes`.
    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError>;

    /// Advances the simulation by one fixed tick using `inputs[0..player_count]`.
    fn step_tick(&mut self, tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError>;
}

/// Result returned by [`RollbackSession::receive_remote_input`] and
/// [`RollbackSession::submit_local_input`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReceiveOutcome {
    /// Input accepted for a future tick or matched the previously predicted simulation input.
    Confirmed,
    /// Identical input already confirmed for `(player, tick)` (idempotent retransmit).
    Duplicate,
    /// Confirmed input differed from the predicted input already simulated at `tick`.
    Mispredicted {
        /// Earliest pending dirty tick (`<= tick`) requiring rollback.
        earliest_dirty_tick: u64,
    },
}

/// Explicit action planned by [`RollbackSession::plan_resimulation`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RollbackAction {
    /// No pending misprediction: advance simulation normally at `tick`.
    Advance {
        /// Next tick to simulate.
        tick: u64,
    },
    /// Pending misprediction: restore `restore_tick` and resimulate `resim_steps` ticks.
    RollbackAndResimulate {
        /// Checkpoint tick to load before resimulating.
        restore_tick: u64,
        /// Bounded number of ticks to resimulate (`1..=max_resim_steps_per_tick`).
        resim_steps: usize,
        /// `true` if `restore_tick + resim_steps == current_tick`, allowing normal advance next.
        will_catch_up: bool,
    },
}

/// Deterministic telemetry snapshot exposed by [`RollbackSession`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RollbackTelemetry {
    /// Next tick to be simulated (`0` at initialization).
    pub current_tick: u64,
    /// Highest contiguous tick `0..=T` where all players have confirmed inputs, or `None`.
    pub confirmed_tick: Option<u64>,
    /// Total number of rollback restore/resimulate passes executed.
    pub rollback_count: u64,
    /// Total number of ticks re-executed during rollbacks.
    pub resimulated_frames_total: u64,
    /// Maximum rollback depth (`current_tick - restore_tick`) observed so far.
    pub max_rollback_depth_seen: usize,
    /// SHA-256 digest of the most recently sealed checkpoint snapshot.
    pub last_checkpoint_digest: [u8; DIGEST_BYTES],
}

/// Summary returned by [`RollbackSession::step_with_sim`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepOutcome {
    /// Tick that was advanced forward, if the session caught up and stepped `current_tick`.
    pub simulated_tick: Option<u64>,
    /// Checkpoint tick restored if a rollback ran during this step.
    pub rolled_back_to: Option<u64>,
    /// Number of ticks resimulated during this step (`0..=max_resim_steps_per_tick`).
    pub resimulated_steps: usize,
    /// `true` when `current_tick` advanced by `1`; `false` when budget split a rollback.
    pub advanced: bool,
    /// Updated telemetry after completing the step.
    pub telemetry: RollbackTelemetry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct InputSlot {
    occupied: bool,
    tick: u64,
    confirmed: Option<InputFrame>,
    simulated_with: Option<InputFrame>,
}

impl InputSlot {
    const fn empty() -> Self {
        Self {
            occupied: false,
            tick: 0,
            confirmed: None,
            simulated_with: None,
        }
    }
}

/// Bounded rollback and input-prediction state machine with zero hot-path allocation.
///
/// Pre-allocates the [`CheckpointStore`], per-player confirmed/simulated input ring
/// (`player_count * 64` slots), scratch snapshot buffer, and per-tick input slice at
/// construction in [`RollbackSession::new`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RollbackSession {
    config: RollbackConfig,
    checkpoints: CheckpointStore,
    ckpt_backup: CheckpointStore,
    ckpt_slots_cap: usize,
    ckpt_slot_ticks: [Option<u64>; 64],
    ckpt_write_cursor: usize,
    slots: Vec<InputSlot>,
    last_confirmed_before_ring: [Option<(u64, InputFrame)>; MAX_PLAYERS as usize],
    scratch_state: Vec<u8>,
    scratch_compact: Vec<u8>,
    scratch_inputs: Vec<InputFrame>,
    current_tick: u64,
    confirmed_tick: Option<u64>,
    pending_rollback_tick: Option<u64>,
    initialized: bool,
    rollback_count: u64,
    resimulated_frames_total: u64,
    max_rollback_depth_seen: usize,
    last_checkpoint_digest: [u8; DIGEST_BYTES],
}

impl RollbackSession {
    /// Allocates and validates a new [`RollbackSession`] with fixed pre-allocated buffers.
    pub fn new(config: RollbackConfig) -> Result<Self, RollbackError> {
        config.validate()?;
        let ckpt_slots_cap = (config.max_rollback_frames + 1) * 2;
        let checkpoints = CheckpointStore::new(ckpt_slots_cap, config.max_state_bytes)
            .map_err(RollbackError::from)?;
        let ckpt_backup = CheckpointStore::new(ckpt_slots_cap, config.max_state_bytes)
            .map_err(RollbackError::from)?;
        let total_slots = usize::from(config.player_count) * INPUT_RING_CAPACITY;
        Ok(Self {
            config,
            checkpoints,
            ckpt_backup,
            ckpt_slots_cap,
            ckpt_slot_ticks: [None; 64],
            ckpt_write_cursor: 0,
            slots: vec![InputSlot::empty(); total_slots],
            last_confirmed_before_ring: [None; MAX_PLAYERS as usize],
            scratch_state: vec![0_u8; config.max_state_bytes],
            scratch_compact: vec![0_u8; config.max_state_bytes],
            scratch_inputs: vec![InputFrame::neutral(); usize::from(config.player_count)],
            current_tick: 0,
            confirmed_tick: None,
            pending_rollback_tick: None,
            initialized: false,
            rollback_count: 0,
            resimulated_frames_total: 0,
            max_rollback_depth_seen: 0,
            last_checkpoint_digest: [0_u8; DIGEST_BYTES],
        })
    }

    /// Returns the validated session configuration.
    #[inline]
    pub const fn config(&self) -> &RollbackConfig {
        &self.config
    }

    /// Returns the next simulation tick to execute.
    #[inline]
    pub const fn current_tick(&self) -> u64 {
        self.current_tick
    }

    /// Returns the highest contiguous tick confirmed across all players, if any.
    #[inline]
    pub const fn confirmed_tick(&self) -> Option<u64> {
        self.confirmed_tick
    }

    /// Returns the earliest dirty tick awaiting rollback, if any.
    #[inline]
    pub const fn pending_rollback_tick(&self) -> Option<u64> {
        self.pending_rollback_tick
    }

    /// Returns the current deterministic telemetry snapshot.
    #[inline]
    pub const fn telemetry(&self) -> RollbackTelemetry {
        RollbackTelemetry {
            current_tick: self.current_tick,
            confirmed_tick: self.confirmed_tick,
            rollback_count: self.rollback_count,
            resimulated_frames_total: self.resimulated_frames_total,
            max_rollback_depth_seen: self.max_rollback_depth_seen,
            last_checkpoint_digest: self.last_checkpoint_digest,
        }
    }

    /// Seeds the initial simulation checkpoint at tick `0` without stepping (`0` alloc).
    pub fn seed_initial_state(&mut self, state_bytes: &[u8]) -> Result<(), RollbackError> {
        if self.current_tick != 0 {
            return Err(RollbackError::FrameTooOld);
        }
        if state_bytes.len() > self.config.max_state_bytes {
            return Err(RollbackError::StateTooLarge);
        }
        self.clear_checkpoints();
        self.seal_checkpoint(0, state_bytes)?;
        self.initialized = true;
        Ok(())
    }

    #[inline]
    fn slot_index(player: u8, tick: u64) -> usize {
        let ring_pos = (tick % (INPUT_RING_CAPACITY as u64)) as usize;
        usize::from(player) * INPUT_RING_CAPACITY + ring_pos
    }

    fn get_slot(&self, player: u8, tick: u64) -> Option<&InputSlot> {
        let slot = &self.slots[Self::slot_index(player, tick)];
        if slot.occupied && slot.tick == tick {
            Some(slot)
        } else {
            None
        }
    }

    fn get_or_init_slot_mut(&mut self, player: u8, tick: u64) -> &mut InputSlot {
        let idx = Self::slot_index(player, tick);
        let slot = &mut self.slots[idx];
        if !slot.occupied || slot.tick != tick {
            *slot = InputSlot {
                occupied: true,
                tick,
                confirmed: None,
                simulated_with: None,
            };
        }
        slot
    }

    fn validate_player(&self, player: u8) -> Result<(), RollbackError> {
        if player >= self.config.player_count {
            return Err(RollbackError::InvalidPlayer);
        }
        Ok(())
    }

    /// Submits local input for `player` scheduled at `current_tick + input_delay_frames` (`0` alloc).
    ///
    /// Returns the target tick at which the input was confirmed. Fails with
    /// [`RollbackError::TickOverflow`] if `current_tick + input_delay_frames` overflows `u64::MAX`.
    pub fn submit_local_input(
        &mut self,
        player: u8,
        frame: InputFrame,
    ) -> Result<u64, RollbackError> {
        self.validate_player(player)?;
        frame.validate()?;
        let delay = self.config.input_delay_frames as u64;
        let target_tick = self
            .current_tick
            .checked_add(delay)
            .ok_or(RollbackError::TickOverflow)?;
        self.record_confirmed_input(player, target_tick, frame)?;
        Ok(target_tick)
    }

    /// Receives and validates a remote confirmed input for `(player, tick)` (`0` alloc).
    ///
    /// Rejects out-of-range players, invalid axis values (`-32768`), frames older than
    /// `current_tick - max_rollback_frames` (`FrameTooOld`), frames beyond
    /// `current_tick + max_rollback_frames + MAX_FUTURE_SLACK` (`FrameTooFarAhead`),
    /// and conflicting double-confirmations (`ConflictingConfirmedInput`).
    pub fn receive_remote_input(
        &mut self,
        player: u8,
        tick: u64,
        frame: InputFrame,
    ) -> Result<ReceiveOutcome, RollbackError> {
        self.validate_player(player)?;
        frame.validate()?;
        validate_receive_tick(tick, self.current_tick, self.config.max_rollback_frames)?;
        self.record_confirmed_input(player, tick, frame)
    }

    fn record_confirmed_input(
        &mut self,
        player: u8,
        tick: u64,
        frame: InputFrame,
    ) -> Result<ReceiveOutcome, RollbackError> {
        if let Some(existing_slot) = self.get_slot(player, tick) {
            if let Some(existing_frame) = existing_slot.confirmed {
                if existing_frame == frame {
                    return Ok(ReceiveOutcome::Duplicate);
                }
                return Err(RollbackError::ConflictingConfirmedInput);
            }
        }

        let slot = self.get_or_init_slot_mut(player, tick);
        slot.confirmed = Some(frame);
        let simulated = slot.simulated_with;

        let mut outcome = ReceiveOutcome::Confirmed;
        if tick < self.current_tick {
            if let Some(used_frame) = simulated {
                if used_frame != frame {
                    let dirty = match self.pending_rollback_tick {
                        Some(existing) => existing.min(tick),
                        None => tick,
                    };
                    self.pending_rollback_tick = Some(dirty);
                    outcome = ReceiveOutcome::Mispredicted {
                        earliest_dirty_tick: dirty,
                    };
                }
            }
        }

        self.advance_confirmed_tick_cursor();
        Ok(outcome)
    }

    fn all_players_confirmed(&self, tick: u64) -> bool {
        for p in 0..self.config.player_count {
            match self.get_slot(p, tick) {
                Some(slot) if slot.confirmed.is_some() => {}
                _ => return false,
            }
        }
        true
    }

    fn advance_confirmed_tick_cursor(&mut self) {
        let max_ring_tick = self
            .current_tick
            .saturating_add(self.config.max_rollback_frames as u64)
            .saturating_add(MAX_FUTURE_SLACK);
        let mut next = match self.confirmed_tick {
            Some(t) => match t.checked_add(1) {
                Some(n) => n,
                None => return,
            },
            None => 0,
        };
        let min_tick = self
            .current_tick
            .saturating_sub(self.config.max_rollback_frames as u64);
        if next < min_tick {
            return;
        }
        for _ in 0..INPUT_RING_CAPACITY {
            if next > max_ring_tick || !self.all_players_confirmed(next) {
                break;
            }
            self.confirmed_tick = Some(next);
            match next.checked_add(1) {
                Some(n) => next = n,
                None => break,
            }
        }
    }

    /// Predicts input for `(player, tick)` using repeat-last-confirmed prediction (`0` alloc).
    ///
    /// Returns the confirmed input for `(player, tick)` if available; otherwise repeats the
    /// most recent confirmed input at or before `tick`, or [`InputFrame::neutral()`] if none exists.
    pub fn predict_input(&self, player: u8, tick: u64) -> Result<InputFrame, RollbackError> {
        self.validate_player(player)?;
        if let Some(slot) = self.get_slot(player, tick) {
            if let Some(confirmed) = slot.confirmed {
                return Ok(confirmed);
            }
        }

        let min_ring_tick = self
            .current_tick
            .saturating_sub(self.config.max_rollback_frames as u64);
        let max_ring_tick = self
            .current_tick
            .saturating_add(self.config.max_rollback_frames as u64)
            .saturating_add(MAX_FUTURE_SLACK);

        let search_top = tick.min(max_ring_tick);
        if search_top >= min_ring_tick {
            let mut probe = search_top;
            for _ in 0..INPUT_RING_CAPACITY {
                if let Some(slot) = self.get_slot(player, probe) {
                    if let Some(confirmed) = slot.confirmed {
                        return Ok(confirmed);
                    }
                }
                if probe == min_ring_tick {
                    break;
                }
                probe -= 1;
            }
        }

        if let Some((last_tick, last_frame)) = self.last_confirmed_before_ring[usize::from(player)]
        {
            if last_tick <= tick {
                return Ok(last_frame);
            }
        }

        Ok(InputFrame::neutral())
    }

    /// Resolves inputs for all players at `tick` into `out` and marks `simulated_with` (`0` alloc).
    pub fn resolve_inputs_for_tick(
        &mut self,
        tick: u64,
        out: &mut [InputFrame],
    ) -> Result<(), RollbackError> {
        let player_count = usize::from(self.config.player_count);
        if out.len() < player_count {
            return Err(RollbackError::BufferTooSmall);
        }
        for (idx, dst) in out[..player_count].iter_mut().enumerate() {
            let player = idx as u8;
            let frame = self.predict_input(player, tick)?;
            *dst = frame;
            let slot = self.get_or_init_slot_mut(player, tick);
            slot.simulated_with = Some(frame);
        }
        Ok(())
    }

    fn resolve_into_scratch_inputs(&mut self, tick: u64) -> Result<(), RollbackError> {
        for player in 0..self.config.player_count {
            let frame = self.predict_input(player, tick)?;
            self.scratch_inputs[usize::from(player)] = frame;
            let slot = self.get_or_init_slot_mut(player, tick);
            slot.simulated_with = Some(frame);
        }
        Ok(())
    }

    /// Plans the next forward advance or bounded rollback action (`0` alloc).
    pub fn plan_resimulation(&self) -> RollbackAction {
        match self.pending_rollback_tick {
            Some(restore_tick) if restore_tick < self.current_tick => {
                let needed = (self.current_tick - restore_tick) as usize;
                let resim_steps = needed.min(self.config.max_resim_steps_per_tick);
                let will_catch_up = resim_steps == needed;
                RollbackAction::RollbackAndResimulate {
                    restore_tick,
                    resim_steps,
                    will_catch_up,
                }
            }
            _ => RollbackAction::Advance {
                tick: self.current_tick,
            },
        }
    }

    /// Loads and SHA-256-verifies the stored checkpoint for `tick` into `out_buf` (`0` alloc).
    pub fn load_checkpoint_into(
        &self,
        tick: u64,
        out_buf: &mut [u8],
    ) -> Result<(usize, [u8; DIGEST_BYTES]), RollbackError> {
        let info = self
            .checkpoints
            .load_latest_at_or_before_into(tick, out_buf)
            .map_err(|_| RollbackError::MissingCheckpoint)?;
        if info.tick != tick {
            return Err(RollbackError::MissingCheckpoint);
        }
        Ok((info.payload_len, info.payload_sha256))
    }

    /// Advances `current_tick` by one frame after the caller stepped `current_tick` manually (`0` alloc).
    ///
    /// Fails with [`RollbackError::PendingRollback`] if a misprediction rollback must be
    /// resolved first, or [`RollbackError::TickOverflow`] if `current_tick == u64::MAX`.
    pub fn advance_frame(&mut self, post_state: &[u8]) -> Result<u64, RollbackError> {
        if let Some(dirty) = self.pending_rollback_tick {
            if dirty < self.current_tick {
                return Err(RollbackError::PendingRollback);
            }
            self.pending_rollback_tick = None;
        }
        if post_state.len() > self.config.max_state_bytes {
            return Err(RollbackError::StateTooLarge);
        }
        let next_tick = self
            .current_tick
            .checked_add(1)
            .ok_or(RollbackError::TickOverflow)?;

        self.seal_checkpoint(next_tick, post_state)?;
        let old_tick = self.current_tick;
        self.current_tick = next_tick;
        self.initialized = true;
        self.evict_expired_tick(old_tick);
        self.advance_confirmed_tick_cursor();
        Ok(next_tick)
    }

    /// Commits one manually executed resimulation step at `tick` (`0` alloc).
    pub fn commit_resim_step(
        &mut self,
        tick: u64,
        post_state: &[u8],
    ) -> Result<RollbackAction, RollbackError> {
        let Some(dirty) = self.pending_rollback_tick else {
            return Err(RollbackError::FrameTooOld);
        };
        if tick != dirty || tick >= self.current_tick {
            return Err(RollbackError::FrameTooOld);
        }
        if post_state.len() > self.config.max_state_bytes {
            return Err(RollbackError::StateTooLarge);
        }
        self.truncate_checkpoints_after(tick);
        self.seal_checkpoint(tick + 1, post_state)?;
        self.resimulated_frames_total = self.resimulated_frames_total.saturating_add(1);
        let next_dirty = tick + 1;
        if next_dirty >= self.current_tick {
            self.pending_rollback_tick = None;
        } else {
            self.pending_rollback_tick = Some(next_dirty);
        }
        Ok(self.plan_resimulation())
    }

    fn clear_checkpoints(&mut self) {
        self.checkpoints.clear_reset();
        self.ckpt_slot_ticks = [None; 64];
        self.ckpt_write_cursor = 0;
    }

    fn truncate_checkpoints_after(&mut self, max_tick: u64) {
        self.checkpoints.truncate_after(max_tick);
        for slot_tick in self.ckpt_slot_ticks.iter_mut().take(self.ckpt_slots_cap) {
            if matches!(*slot_tick, Some(t) if t > max_tick) {
                *slot_tick = None;
            }
        }
    }

    fn compact_live_checkpoints_before(
        &mut self,
        min_live_tick: u64,
        upper_excl: u64,
    ) -> Result<(), RollbackError> {
        self.ckpt_backup.clear_reset();
        let mut new_slot_ticks = [None; 64];
        let mut new_cursor = 0_usize;
        for t in min_live_tick..upper_excl {
            if let Some(info) = self.checkpoints.latest_at_or_before(t) {
                if info.tick == t {
                    let loaded = self
                        .checkpoints
                        .load_checkpoint_into(info.slot_index, &mut self.scratch_compact)
                        .map_err(RollbackError::from)?;
                    let slot = self
                        .ckpt_backup
                        .save_checkpoint(t, &self.scratch_compact[..loaded.payload_len])
                        .map_err(RollbackError::from)?;
                    new_slot_ticks[slot] = Some(t);
                    new_cursor = (slot + 1) % self.ckpt_slots_cap;
                }
            }
        }
        core::mem::swap(&mut self.checkpoints, &mut self.ckpt_backup);
        self.ckpt_slot_ticks = new_slot_ticks;
        self.ckpt_write_cursor = new_cursor;
        Ok(())
    }

    fn ensure_write_slot_safe(&mut self, save_tick: u64) -> Result<(), RollbackError> {
        let min_live_tick = self
            .current_tick
            .saturating_sub(self.config.max_rollback_frames as u64);
        if let Some(victim_tick) = self.ckpt_slot_ticks[self.ckpt_write_cursor] {
            if victim_tick >= min_live_tick && victim_tick < save_tick {
                self.compact_live_checkpoints_before(min_live_tick, save_tick)?;
            }
        }
        Ok(())
    }

    fn seal_checkpoint(&mut self, tick: u64, state_bytes: &[u8]) -> Result<(), RollbackError> {
        self.ensure_write_slot_safe(tick)?;
        let slot = self
            .checkpoints
            .save_checkpoint(tick, state_bytes)
            .map_err(RollbackError::from)?;
        self.ckpt_slot_ticks[slot] = Some(tick);
        self.ckpt_write_cursor = (slot + 1) % self.ckpt_slots_cap;
        let info = self
            .checkpoints
            .verify_checkpoint(slot)
            .map_err(RollbackError::from)?;
        self.last_checkpoint_digest = info.payload_sha256;
        Ok(())
    }

    fn seal_checkpoint_from_scratch(&mut self, tick: u64, len: usize) -> Result<(), RollbackError> {
        self.ensure_write_slot_safe(tick)?;
        let slot = self
            .checkpoints
            .save_checkpoint(tick, &self.scratch_state[..len])
            .map_err(RollbackError::from)?;
        self.ckpt_slot_ticks[slot] = Some(tick);
        self.ckpt_write_cursor = (slot + 1) % self.ckpt_slots_cap;
        let info = self
            .checkpoints
            .verify_checkpoint(slot)
            .map_err(RollbackError::from)?;
        self.last_checkpoint_digest = info.payload_sha256;
        Ok(())
    }

    fn evict_expired_tick(&mut self, old_current_tick: u64) {
        if let Some(evicted_tick) =
            old_current_tick.checked_sub(self.config.max_rollback_frames as u64)
        {
            for p in 0..self.config.player_count {
                let idx = Self::slot_index(p, evicted_tick);
                let slot = &mut self.slots[idx];
                if slot.occupied && slot.tick == evicted_tick {
                    if let Some(confirmed) = slot.confirmed {
                        self.last_confirmed_before_ring[usize::from(p)] =
                            Some((evicted_tick, confirmed));
                    }
                    *slot = InputSlot::empty();
                }
            }
        }
    }

    /// Executes one session tick over `sim`: resolves any pending misprediction via bounded
    /// rollback (`<= max_resim_steps_per_tick <= max_rollback_frames`) and advances `current_tick`
    /// when caught up (`0` alloc).
    pub fn step_with_sim<S: RollbackSim>(
        &mut self,
        sim: &mut S,
    ) -> Result<StepOutcome, RollbackError> {
        if !self.initialized {
            let len = sim.save_state(&mut self.scratch_state)?;
            if len > self.config.max_state_bytes {
                return Err(RollbackError::StateTooLarge);
            }
            self.seal_checkpoint_from_scratch(self.current_tick, len)?;
            self.initialized = true;
        }

        match self.plan_resimulation() {
            RollbackAction::RollbackAndResimulate {
                restore_tick,
                resim_steps,
                will_catch_up,
            } => {
                if will_catch_up && self.current_tick == u64::MAX {
                    return Err(RollbackError::TickOverflow);
                }
                let info = self
                    .checkpoints
                    .load_latest_at_or_before_into(restore_tick, &mut self.scratch_state)
                    .map_err(|_| RollbackError::MissingCheckpoint)?;
                if info.tick != restore_tick {
                    return Err(RollbackError::MissingCheckpoint);
                }
                sim.load_state(&self.scratch_state[..info.payload_len])?;
                self.truncate_checkpoints_after(restore_tick);

                let depth = (self.current_tick - restore_tick) as usize;
                self.rollback_count = self.rollback_count.saturating_add(1);
                self.max_rollback_depth_seen = self.max_rollback_depth_seen.max(depth);

                for offset in 0..resim_steps {
                    let t = restore_tick + offset as u64;
                    self.resolve_into_scratch_inputs(t)?;
                    sim.step_tick(t, &self.scratch_inputs)?;
                    let len = sim.save_state(&mut self.scratch_state)?;
                    if len > self.config.max_state_bytes {
                        return Err(RollbackError::StateTooLarge);
                    }
                    self.seal_checkpoint_from_scratch(t + 1, len)?;
                }
                self.resimulated_frames_total = self
                    .resimulated_frames_total
                    .saturating_add(resim_steps as u64);

                if !will_catch_up {
                    self.pending_rollback_tick = Some(restore_tick + resim_steps as u64);
                    return Ok(StepOutcome {
                        simulated_tick: None,
                        rolled_back_to: Some(restore_tick),
                        resimulated_steps: resim_steps,
                        advanced: false,
                        telemetry: self.telemetry(),
                    });
                }

                self.pending_rollback_tick = None;
                let stepped_tick = self.step_forward_once(sim)?;
                Ok(StepOutcome {
                    simulated_tick: Some(stepped_tick),
                    rolled_back_to: Some(restore_tick),
                    resimulated_steps: resim_steps,
                    advanced: true,
                    telemetry: self.telemetry(),
                })
            }
            RollbackAction::Advance { .. } => {
                let stepped_tick = self.step_forward_once(sim)?;
                Ok(StepOutcome {
                    simulated_tick: Some(stepped_tick),
                    rolled_back_to: None,
                    resimulated_steps: 0,
                    advanced: true,
                    telemetry: self.telemetry(),
                })
            }
        }
    }

    fn step_forward_once<S: RollbackSim>(&mut self, sim: &mut S) -> Result<u64, RollbackError> {
        let tick = self.current_tick;
        let next_tick = tick.checked_add(1).ok_or(RollbackError::TickOverflow)?;
        self.resolve_into_scratch_inputs(tick)?;
        sim.step_tick(tick, &self.scratch_inputs)?;
        let len = sim.save_state(&mut self.scratch_state)?;
        if len > self.config.max_state_bytes {
            return Err(RollbackError::StateTooLarge);
        }
        self.seal_checkpoint_from_scratch(next_tick, len)?;
        self.current_tick = next_tick;
        self.evict_expired_tick(tick);
        self.advance_confirmed_tick_cursor();
        Ok(tick)
    }

    /// Builds a [`SyncChecksum`] for the latest sealed checkpoint (`current_tick`), if initialized.
    pub fn build_sync_checksum(&self) -> Result<SyncChecksum, RollbackError> {
        let info = self
            .checkpoints
            .latest_at_or_before(self.current_tick)
            .ok_or(RollbackError::MissingCheckpoint)?;
        if info.tick != self.current_tick {
            return Err(RollbackError::MissingCheckpoint);
        }
        let verified = self
            .checkpoints
            .verify_checkpoint(info.slot_index)
            .map_err(RollbackError::from)?;
        SyncChecksum::new(
            verified.tick,
            self.config.active_player_mask(),
            verified.payload_sha256,
        )
    }

    /// Decodes a peer `GRB1` packet and verifies it against the local checkpoint at `packet.tick`.
    pub fn verify_session_peer_checksum(
        &self,
        peer_packet: &[u8],
    ) -> Result<SyncChecksum, RollbackError> {
        let packet = SyncChecksum::decode(peer_packet)?;
        if packet.player_mask != self.config.active_player_mask() {
            return Err(RollbackError::InvalidPlayerMask);
        }
        let info = self
            .checkpoints
            .latest_at_or_before(packet.tick)
            .ok_or(RollbackError::MissingCheckpoint)?;
        if info.tick != packet.tick {
            return Err(RollbackError::MissingCheckpoint);
        }
        let verified = self
            .checkpoints
            .verify_checkpoint(info.slot_index)
            .map_err(RollbackError::from)?;
        verify_desync(&verified.payload_sha256, &packet.state_sha256)
            .map_err(RollbackError::from)?;
        Ok(packet)
    }
}

/// Canonical desync checksum packet (`GRB1` v1, 79 bytes fixed little-endian).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyncChecksum {
    /// Simulation tick at which `state_sha256` was computed.
    pub tick: u64,
    /// Non-zero bitmask of participating players (`1..=0x0F`).
    pub player_mask: u8,
    /// FIPS 180-4 SHA-256 digest of the canonical simulation state at `tick`.
    pub state_sha256: [u8; DIGEST_BYTES],
}

impl SyncChecksum {
    /// Constructs and validates a [`SyncChecksum`] packet descriptor.
    pub fn new(
        tick: u64,
        player_mask: u8,
        state_sha256: [u8; DIGEST_BYTES],
    ) -> Result<Self, RollbackError> {
        validate_player_mask(player_mask)?;
        Ok(Self {
            tick,
            player_mask,
            state_sha256,
        })
    }

    /// Encodes this packet into `out` in strict little-endian `GRB1` format with SHA-256 trailer (`0` alloc).
    ///
    /// Leaves `out` untouched on any error.
    pub fn encode_into(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        validate_player_mask(self.player_mask)?;
        if out.len() < SYNC_PACKET_WIRE_BYTES {
            return Err(RollbackError::BufferTooSmall);
        }
        out[0..4].copy_from_slice(&SYNC_PACKET_MAGIC);
        out[4..6].copy_from_slice(&SYNC_PACKET_VERSION.to_le_bytes());
        out[6..14].copy_from_slice(&self.tick.to_le_bytes());
        out[14] = self.player_mask;
        out[15..47].copy_from_slice(&self.state_sha256);

        let packet_digest =
            hash_bytes_sha256(&out[..SYNC_PACKET_PAYLOAD_BYTES]).map_err(RollbackError::from)?;
        out[SYNC_PACKET_PAYLOAD_BYTES..SYNC_PACKET_WIRE_BYTES].copy_from_slice(&packet_digest);
        Ok(SYNC_PACKET_WIRE_BYTES)
    }

    /// Encodes this packet into a fixed 79-byte array (`0` heap alloc).
    pub fn encode_array(&self) -> Result<[u8; SYNC_PACKET_WIRE_BYTES], RollbackError> {
        let mut buf = [0_u8; SYNC_PACKET_WIRE_BYTES];
        self.encode_into(&mut buf)?;
        Ok(buf)
    }

    /// Decodes and authenticates a 79-byte `GRB1` v1 packet (`0` heap alloc).
    ///
    /// Validates exact byte length (`79`), verifies the trailing 32-byte packet SHA-256
    /// in constant time before inspecting header fields (`CWE-345`), and checks magic,
    /// version (`1`), and `player_mask` (`1..=0x0F`).
    pub fn decode(bytes: &[u8]) -> Result<Self, RollbackError> {
        validate_sync_packet_len(bytes.len())?;

        let payload = &bytes[..SYNC_PACKET_PAYLOAD_BYTES];
        let expected_trailer: [u8; DIGEST_BYTES] = bytes
            [SYNC_PACKET_PAYLOAD_BYTES..SYNC_PACKET_WIRE_BYTES]
            .try_into()
            .map_err(|_| RollbackError::TruncatedPacket)?;
        let actual_trailer = hash_bytes_sha256(payload).map_err(RollbackError::from)?;
        if !constant_time_eq_32(&actual_trailer, &expected_trailer) {
            return Err(RollbackError::ChecksumMismatch);
        }

        if payload[0..4] != SYNC_PACKET_MAGIC {
            return Err(RollbackError::InvalidMagic);
        }
        let version_bytes: [u8; 2] = payload[4..6]
            .try_into()
            .map_err(|_| RollbackError::TruncatedPacket)?;
        if u16::from_le_bytes(version_bytes) != SYNC_PACKET_VERSION {
            return Err(RollbackError::UnsupportedVersion);
        }

        let tick_bytes: [u8; 8] = payload[6..14]
            .try_into()
            .map_err(|_| RollbackError::TruncatedPacket)?;
        let tick = u64::from_le_bytes(tick_bytes);
        let player_mask = payload[14];
        validate_player_mask(player_mask)?;

        let state_sha256: [u8; DIGEST_BYTES] = payload[15..47]
            .try_into()
            .map_err(|_| RollbackError::TruncatedPacket)?;

        Ok(Self {
            tick,
            player_mask,
            state_sha256,
        })
    }
}

/// Encodes `packet` into `out` (`GRB1` v1 wire helper, `0` alloc).
pub fn encode_sync_checksum(packet: &SyncChecksum, out: &mut [u8]) -> Result<usize, RollbackError> {
    packet.encode_into(out)
}

/// Decodes and authenticates a `GRB1` v1 wire packet (`0` alloc).
pub fn decode_sync_checksum(bytes: &[u8]) -> Result<SyncChecksum, RollbackError> {
    SyncChecksum::decode(bytes)
}

/// Authenticates `peer_packet` (`GRB1` v1) and compares its state SHA-256 against `local_digest` (`0` alloc).
pub fn verify_peer_checksum(
    local_digest: &[u8; DIGEST_BYTES],
    peer_packet: &[u8],
) -> Result<SyncChecksum, RollbackError> {
    let packet = SyncChecksum::decode(peer_packet)?;
    verify_desync(local_digest, &packet.state_sha256).map_err(RollbackError::from)?;
    Ok(packet)
}

#[cfg(test)]
mod internal_tests {
    use super::*;

    struct DummySim(u64);

    impl RollbackSim for DummySim {
        fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
            out[0..8].copy_from_slice(&self.0.to_le_bytes());
            Ok(8)
        }
        fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
            self.0 = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
            Ok(())
        }
        fn step_tick(&mut self, _tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
            for inp in inputs {
                self.0 = self.0.wrapping_add(inp.buttons_mask);
            }
            Ok(())
        }
    }

    #[test]
    fn cwe_190_u64_max_session_tick_overflow_and_saturating_window() {
        let cfg = RollbackConfig::new(2, 8, 5, 64, 8).unwrap();
        let mut sess = RollbackSession::new(cfg).unwrap();
        sess.current_tick = u64::MAX - 2;
        sess.initialized = true;
        let _ = sess.checkpoints.save_checkpoint(u64::MAX - 2, &[1_u8; 8]);

        // current_tick + delay (5) overflows u64::MAX -> TickOverflow.
        assert_eq!(
            sess.submit_local_input(0, InputFrame::neutral()),
            Err(RollbackError::TickOverflow)
        );
        // Ancient tick 0 rejected cleanly without wraparound.
        assert_eq!(
            sess.receive_remote_input(1, 0, InputFrame::neutral()),
            Err(RollbackError::FrameTooOld)
        );
        // u64::MAX fits inside future slack.
        assert_eq!(
            sess.receive_remote_input(1, u64::MAX, InputFrame::neutral()),
            Ok(ReceiveOutcome::Confirmed)
        );

        sess.current_tick = u64::MAX;
        let mut sim = DummySim(0);
        assert_eq!(
            sess.advance_frame(&[0_u8; 8]),
            Err(RollbackError::TickOverflow)
        );
        assert_eq!(
            sess.step_with_sim(&mut sim),
            Err(RollbackError::TickOverflow)
        );
    }
}
