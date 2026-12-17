//! # Game Replay & Checkpoint (`GBL-051` / `ITEM-30`)
//!
//! A pure Tier 0 (`"capabilities": []`), 100% pure integer, zero-allocation-hot-loop
//! deterministic replay log, versioned binary wire codec, and SHA-256-integrity
//! checkpoint ring built over [`game_input_frame`] (`GBL-050`), [`game_clock`]
//! (`GAME10`), and [`coding_adventures_sha256`].
//!
//! ## 1. Architectural Overview
//!
//! Deterministic rollback, replay verification, and desync detection require three
//! coupled primitives that never allocate on the simulation hot path and never trust
//! unvalidated or unauthenticated byte streams:
//!
//! ```text
//!  GameClockConfig ──► ReplayHeader (magic="GRC1", version=1, fixed_dt_ns, seed, initial_state_sha256)
//!                            │
//!                            ▼
//!  ActionFrame ──────► ReplayLog (linear capacity <= 65_536; non-decreasing tick, unique (tick, player_id))
//!                            │
//!             ┌──────────────┴──────────────┐
//!             ▼                             ▼
//!    encode_replay_into            decode_replay_into
//!    (LE wire + SHA-256)           (authenticate SHA-256 first, validate all, atomic commit)
//!
//!  Simulation State ──► CheckpointStore (flat pre-allocated ring: <= 64 slots x <= 256 KiB)
//!                        ├─ save_checkpoint       (SHA-256 sealed on write, 0 alloc)
//!                        ├─ latest_at_or_before   (rollback / seek lookup, 0 alloc)
//!                        └─ load_checkpoint_into  (verify SHA-256 before copying, atomic)
//! ```
//!
//! ## 2. Wire Format (`GRC1` v1)
//!
//! All multi-byte integers are encoded in strict **little-endian** byte order.
//! Every encoded replay blob ends with a 32-byte FIPS 180-4 SHA-256 trailer over
//! all preceding bytes (`CWE-345` tamper detection):
//!
//! | Section  | Size (bytes) | Layout |
//! |----------|--------------|--------|
//! | Header   | 63           | `magic[4]="GRC1" \| version(u16) \| game_id(u32) \| seed(u64) \| fixed_dt_ns(u64) \| max_players(u8) \| initial_state_sha256[32] \| frame_count(u32)` |
//! | Frame*   | 53 or 85     | `tick(u64) \| player_id(u32) \| buttons_mask(u64) \| axes([i16; 16]) \| digest_tag(u8: 0\|1) \| [state_digest_sha256[32]]` |
//! | Trailer  | 32           | `sha256(header \|\| frames)` |
//!
//! ## 3. Security & Determinism Guarantees
//!
//! - **`CAP001` / `CAP002`**: `#![forbid(unsafe_code)]`, `"capabilities": []`, zero third-party deps.
//! - **100% Pure Integer**: Zero floating-point types or `libm` calls anywhere in the crate.
//! - **Zero Hot-Loop Heap Allocation (`VER07`)**: `push_frame`, `get_frame`, `frames_for_tick`,
//!   `clear_reset`, `encode_replay_into`, `decode_replay_into`, `save_checkpoint`,
//!   `load_checkpoint_into`, `latest_at_or_before`, and `verify_checkpoint` all execute with
//!   `0` bytes of heap allocation.
//! - **Fail-Closed & Atomic**: `decode_replay_into`, `encode_replay_into`, and
//!   `load_checkpoint_into` validate all bounds and SHA-256 digests before writing to caller
//!   outputs, leaving destination buffers/logs completely untouched on any `Err`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::Sha256Hasher;
use game_clock::{GameClockConfig, HARD_MAX_DELTA_NS};
use game_input_frame::{ActionFrame, InputState, PlayerId, AXIS_SLOT_COUNT};

/// Generated pure capability witness module (`CAP001` / `VER23`).
#[allow(dead_code)]
pub mod capabilities;
pub use capabilities::PureCapabilities;

/// Four-byte magic prefix identifying versioned `game-replay-checkpoint` wire payloads.
pub const REPLAY_MAGIC: [u8; 4] = *b"GRC1";

/// Current binary wire format version (`1`).
pub const FORMAT_VERSION: u16 = 1;

/// Maximum number of players supported per tick (`1..=8`).
pub const MAX_PLAYERS: u8 = 8;

/// Maximum frame capacity permitted in a [`ReplayLog`] (`65_536`).
pub const MAX_REPLAY_FRAMES: usize = 65_536;

/// Maximum wire payload size in bytes accepted by the codec (`4 MiB`).
pub const MAX_WIRE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum number of checkpoint slots permitted in a [`CheckpointStore`] (`64`).
pub const MAX_CHECKPOINTS: usize = 64;

/// Maximum checkpoint payload size per slot in bytes (`256 KiB`).
pub const MAX_CHECKPOINT_BYTES: usize = 262_144;

/// Minimum valid fixed simulation timestep in nanoseconds (`1 ns`).
pub const MIN_FIXED_DT_NS: u64 = 1;

/// Maximum valid fixed simulation timestep in nanoseconds (`10 s`, matching `game-clock`).
pub const MAX_FIXED_DT_NS: u64 = HARD_MAX_DELTA_NS;

/// Number of signed 16-bit axis slots per frame, matching `game-input-frame` v1 (`16`).
pub const AXIS_COUNT: usize = AXIS_SLOT_COUNT;

/// Minimum valid signed axis level (`-32767`, matching `game-input-frame` v1).
pub const MIN_AXIS_VALUE: i16 = -32_767;

/// Maximum valid signed axis level (`32767`, matching `game-input-frame` v1).
pub const MAX_AXIS_VALUE: i16 = 32_767;

/// Encoded byte length of a [`ReplayHeader`] including `frame_count` (`63` bytes).
pub const HEADER_WIRE_BYTES: usize = 63;

/// Encoded byte length of a [`ReplayFrame`] without an optional state digest (`53` bytes).
pub const BASE_FRAME_WIRE_BYTES: usize = 53;

/// Byte length of a FIPS 180-4 SHA-256 digest (`32` bytes).
pub const DIGEST_BYTES: usize = 32;

/// Minimum valid wire length (`HEADER_WIRE_BYTES + DIGEST_BYTES = 95` bytes).
pub const MIN_WIRE_BYTES: usize = HEADER_WIRE_BYTES + DIGEST_BYTES;

/// Stable, copyable error codes returned by replay and checkpoint operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayError {
    /// Wire or header magic bytes did not equal `b"GRC1"`.
    InvalidMagic,
    /// Wire or header format version is unsupported (expected `1`).
    UnsupportedVersion,
    /// Fixed timestep is zero or exceeds `MAX_FIXED_DT_NS`.
    InvalidFixedTimestep,
    /// `max_players` is zero or exceeds `MAX_PLAYERS` (`8`).
    InvalidMaxPlayers,
    /// Requested log or checkpoint ring capacity/size is zero or exceeds the hard limit.
    InvalidCapacity,
    /// An axis value was outside the symmetric range `-32767..=32767` (`-32768` is invalid).
    InvalidAxisValue,
    /// A frame's tick decreased relative to the preceding recorded frame.
    NonMonotonicTick,
    /// Duplicate `(tick, player_id)` frame recorded within the same simulation tick.
    DuplicateTickPlayer,
    /// Number of frames recorded for a single tick exceeds `header.max_players`.
    TooManyPlayersForTick,
    /// The replay log reached its pre-allocated frame capacity.
    LogFull,
    /// Wire payload exceeds `MAX_WIRE_BYTES` or length calculation overflowed.
    PayloadTooLarge,
    /// Caller-provided destination slice is smaller than the required byte count.
    BufferTooSmall,
    /// Wire slice ended before header, frame table, or trailing SHA-256 could be read.
    TruncatedInput,
    /// Wire payload contained unexpected trailing bytes after the declared `frame_count`.
    TrailingBytes,
    /// A frame carried an invalid optional-digest tag (must be `0` or `1`).
    CorruptFrameEncoding,
    /// Wire SHA-256 trailer did not match the preceding payload bytes (`CWE-345`).
    ChecksumMismatch,
    /// Checkpoint payload exceeds the store's configured `max_payload_bytes`.
    CheckpointTooLarge,
    /// Requested checkpoint slot or tick was not present in the ring.
    CheckpointNotFound,
    /// Stored checkpoint bytes failed SHA-256 integrity verification (`CWE-345`).
    CheckpointCorrupt,
    /// Deterministic state digest mismatch between expected and actual simulation states.
    DesyncDetected,
    /// Requested frame digest verification on a frame with `state_digest_sha256: None`.
    MissingStateDigest,
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidMagic => "invalid replay magic (expected GRC1)",
            Self::UnsupportedVersion => "unsupported replay format version",
            Self::InvalidFixedTimestep => "fixed_dt_ns must be in 1..=MAX_FIXED_DT_NS",
            Self::InvalidMaxPlayers => "max_players must be in 1..=MAX_PLAYERS",
            Self::InvalidCapacity => "capacity or slot size is zero or exceeds hard bound",
            Self::InvalidAxisValue => "axis level must be in -32767..=32767",
            Self::NonMonotonicTick => "frame tick must be non-decreasing",
            Self::DuplicateTickPlayer => "duplicate (tick, player_id) in replay log",
            Self::TooManyPlayersForTick => "player frames on tick exceed max_players",
            Self::LogFull => "replay log reached pre-allocated capacity",
            Self::PayloadTooLarge => "wire payload exceeds MAX_WIRE_BYTES",
            Self::BufferTooSmall => "destination buffer is smaller than required size",
            Self::TruncatedInput => "replay wire payload is truncated",
            Self::TrailingBytes => "unexpected trailing bytes in replay wire payload",
            Self::CorruptFrameEncoding => "invalid frame digest presence tag in wire stream",
            Self::ChecksumMismatch => "replay wire SHA-256 checksum mismatch",
            Self::CheckpointTooLarge => "checkpoint payload exceeds slot byte limit",
            Self::CheckpointNotFound => "requested checkpoint slot or tick not found",
            Self::CheckpointCorrupt => "checkpoint payload failed SHA-256 integrity check",
            Self::DesyncDetected => "deterministic replay state digest mismatch",
            Self::MissingStateDigest => "frame has no recorded state_digest_sha256",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ReplayError {}

/// Computes the FIPS 180-4 SHA-256 digest of `data` using checked streaming updates.
pub fn hash_bytes_sha256(data: &[u8]) -> Result<[u8; DIGEST_BYTES], ReplayError> {
    let mut hasher = Sha256Hasher::new();
    hasher
        .try_update(data)
        .map_err(|_| ReplayError::PayloadTooLarge)?;
    Ok(hasher.digest())
}

/// Constant-time 32-byte digest comparison returning `true` iff all bytes match.
#[inline]
fn constant_time_eq_32(lhs: &[u8; DIGEST_BYTES], rhs: &[u8; DIGEST_BYTES]) -> bool {
    let mut diff = 0_u8;
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Verifies that `actual_digest` matches `expected_digest` in constant time.
///
/// # Errors
/// Returns [`ReplayError::DesyncDetected`] if any bit differs.
pub fn verify_desync(
    expected_digest: &[u8; DIGEST_BYTES],
    actual_digest: &[u8; DIGEST_BYTES],
) -> Result<(), ReplayError> {
    if constant_time_eq_32(expected_digest, actual_digest) {
        Ok(())
    } else {
        Err(ReplayError::DesyncDetected)
    }
}

/// Validates header parameters matching the formal Warrant contract (`VER04m`).
pub fn validate_header_params(
    format_version: u16,
    fixed_dt_ns: u64,
    max_players: u8,
) -> Result<(), ReplayError> {
    if format_version != FORMAT_VERSION {
        return Err(ReplayError::UnsupportedVersion);
    }
    if !(MIN_FIXED_DT_NS..=MAX_FIXED_DT_NS).contains(&fixed_dt_ns) {
        return Err(ReplayError::InvalidFixedTimestep);
    }
    if max_players == 0 || max_players > MAX_PLAYERS {
        return Err(ReplayError::InvalidMaxPlayers);
    }
    Ok(())
}

/// Validates a replay log frame capacity (`1..=MAX_REPLAY_FRAMES`).
pub fn validate_log_capacity(capacity: usize) -> Result<(), ReplayError> {
    if capacity == 0 || capacity > MAX_REPLAY_FRAMES {
        return Err(ReplayError::InvalidCapacity);
    }
    Ok(())
}

/// Validates a single signed axis level against `-32767..=32767`.
#[inline]
pub const fn validate_axis_level(axis: i16) -> Result<(), ReplayError> {
    if axis < MIN_AXIS_VALUE {
        Err(ReplayError::InvalidAxisValue)
    } else {
        Ok(())
    }
}

/// Validates a wire byte count against `MIN_WIRE_BYTES..=MAX_WIRE_BYTES`.
pub fn validate_wire_size(wire_bytes: usize) -> Result<(), ReplayError> {
    if wire_bytes < MIN_WIRE_BYTES {
        return Err(ReplayError::TruncatedInput);
    }
    if wire_bytes > MAX_WIRE_BYTES {
        return Err(ReplayError::PayloadTooLarge);
    }
    Ok(())
}

/// Validates checkpoint ring dimensions (`1..=MAX_CHECKPOINTS`, `1..=MAX_CHECKPOINT_BYTES`).
pub fn validate_checkpoint_config(
    max_slots: usize,
    max_payload_bytes: usize,
) -> Result<(), ReplayError> {
    if max_slots == 0
        || max_slots > MAX_CHECKPOINTS
        || max_payload_bytes == 0
        || max_payload_bytes > MAX_CHECKPOINT_BYTES
    {
        return Err(ReplayError::InvalidCapacity);
    }
    Ok(())
}

/// Validates a checkpoint payload byte length against a configured slot limit.
pub fn validate_checkpoint_payload(
    payload_bytes: usize,
    max_payload_bytes: usize,
) -> Result<(), ReplayError> {
    if max_payload_bytes == 0 || max_payload_bytes > MAX_CHECKPOINT_BYTES {
        return Err(ReplayError::InvalidCapacity);
    }
    if payload_bytes > max_payload_bytes {
        return Err(ReplayError::CheckpointTooLarge);
    }
    Ok(())
}

/// Deterministic replay header anchoring identity, seed, fixed timestep, and initial state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplayHeader {
    /// Four-byte format magic (`b"GRC1"`).
    pub magic: [u8; 4],
    /// Wire format version (`1`).
    pub format_version: u16,
    /// Caller-assigned game or simulation identifier.
    pub game_id: u32,
    /// Deterministic PRNG seed used to initialize the simulation.
    pub seed: u64,
    /// Fixed simulation timestep in integer nanoseconds (`1..=MAX_FIXED_DT_NS`).
    pub fixed_dt_ns: u64,
    /// Maximum number of player frames allowed per tick (`1..=MAX_PLAYERS`).
    pub max_players: u8,
    /// SHA-256 digest of the initial serialized simulation state at tick `0`.
    pub initial_state_sha256: [u8; DIGEST_BYTES],
}

impl ReplayHeader {
    /// Constructs and validates a v1 replay header.
    pub fn new(
        game_id: u32,
        seed: u64,
        fixed_dt_ns: u64,
        max_players: u8,
        initial_state_sha256: [u8; DIGEST_BYTES],
    ) -> Result<Self, ReplayError> {
        let header = Self {
            magic: REPLAY_MAGIC,
            format_version: FORMAT_VERSION,
            game_id,
            seed,
            fixed_dt_ns,
            max_players,
            initial_state_sha256,
        };
        header.validate()?;
        Ok(header)
    }

    /// Constructs and validates a replay header directly from a `game-clock` configuration.
    pub fn from_clock_config(
        game_id: u32,
        seed: u64,
        clock: &GameClockConfig,
        max_players: u8,
        initial_state_sha256: [u8; DIGEST_BYTES],
    ) -> Result<Self, ReplayError> {
        clock
            .validate()
            .map_err(|_| ReplayError::InvalidFixedTimestep)?;
        Self::new(
            game_id,
            seed,
            clock.fixed_dt_ns,
            max_players,
            initial_state_sha256,
        )
    }

    /// Validates magic, format version, `fixed_dt_ns`, and `max_players` bounds.
    pub fn validate(&self) -> Result<(), ReplayError> {
        if self.magic != REPLAY_MAGIC {
            return Err(ReplayError::InvalidMagic);
        }
        validate_header_params(self.format_version, self.fixed_dt_ns, self.max_players)
    }
}

/// One deterministic per-player input snapshot for a single simulation tick.
///
/// Mirrors [`game_input_frame`]'s 64-button mask and 16 signed absolute axes
/// (`-32767..=32767`), with an optional compact SHA-256 simulation state digest
/// for periodic or per-tick desync verification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplayFrame {
    /// Simulation tick index assigned by the caller (`u64`, monotonic non-decreasing in logs).
    pub tick: u64,
    /// Opaque player key (`u32`, matching `game_input_frame::PlayerId`).
    pub player_id: u32,
    /// 64-bit held-button level bitmask (`0..=63`).
    pub buttons_mask: u64,
    /// 16 signed absolute axis levels (`-32767..=32767`).
    pub axes: [i16; AXIS_COUNT],
    /// Optional SHA-256 digest of the post-tick simulation state for desync checks.
    pub state_digest_sha256: Option<[u8; DIGEST_BYTES]>,
}

impl ReplayFrame {
    /// Constructs and validates a replay frame.
    pub fn new(
        tick: u64,
        player_id: u32,
        buttons_mask: u64,
        axes: [i16; AXIS_COUNT],
        state_digest_sha256: Option<[u8; DIGEST_BYTES]>,
    ) -> Result<Self, ReplayError> {
        let frame = Self {
            tick,
            player_id,
            buttons_mask,
            axes,
            state_digest_sha256,
        };
        frame.validate()?;
        Ok(frame)
    }

    /// Builds a validated [`ReplayFrame`] from a reduced [`game_input_frame::ActionFrame`].
    pub fn from_action_frame(
        frame: &ActionFrame,
        state_digest_sha256: Option<[u8; DIGEST_BYTES]>,
    ) -> Result<Self, ReplayError> {
        Self::new(
            frame.tick,
            frame.player_id.get(),
            frame.held_buttons,
            frame.axes,
            state_digest_sha256,
        )
    }

    /// Converts this frame into a [`game_input_frame::InputState`] for feeding `reduce_frame`.
    pub fn to_input_state(&self) -> Result<InputState, ReplayError> {
        self.validate()?;
        Ok(InputState {
            player_id: PlayerId::new(self.player_id),
            held_buttons: self.buttons_mask,
            axes: self.axes,
        })
    }

    /// Reconstructs a [`game_input_frame::ActionFrame`] with caller-supplied edge masks.
    pub fn to_action_frame(
        &self,
        pressed_buttons: u64,
        released_buttons: u64,
    ) -> Result<ActionFrame, ReplayError> {
        self.validate()?;
        Ok(ActionFrame {
            player_id: PlayerId::new(self.player_id),
            tick: self.tick,
            held_buttons: self.buttons_mask,
            pressed_buttons,
            released_buttons,
            axes: self.axes,
        })
    }

    /// Validates all 16 axis values against `-32767..=32767`.
    pub fn validate(&self) -> Result<(), ReplayError> {
        for &axis in &self.axes {
            validate_axis_level(axis)?;
        }
        Ok(())
    }

    /// Verifies `actual_digest` against this frame's recorded `state_digest_sha256`.
    pub fn verify_state_digest(
        &self,
        actual_digest: &[u8; DIGEST_BYTES],
    ) -> Result<(), ReplayError> {
        match self.state_digest_sha256 {
            Some(ref expected) => verify_desync(expected, actual_digest),
            None => Err(ReplayError::MissingStateDigest),
        }
    }

    /// Returns the exact encoded wire byte length of this frame (`53` or `85`).
    #[inline]
    pub const fn wire_len(&self) -> usize {
        if self.state_digest_sha256.is_some() {
            BASE_FRAME_WIRE_BYTES + DIGEST_BYTES
        } else {
            BASE_FRAME_WIRE_BYTES
        }
    }
}

/// Pre-allocated fixed-capacity linear replay frame recorder (`<= MAX_REPLAY_FRAMES`).
///
/// Enforces non-decreasing `tick`, unique `(tick, player_id)` pairs, and at most
/// `header.max_players` frames per tick, with zero heap allocation on every
/// hot-loop operation (`push_frame`, `get_frame`, `frames_for_tick`, `clear_reset`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayLog {
    header: ReplayHeader,
    capacity: usize,
    frames: Vec<ReplayFrame>,
}

impl ReplayLog {
    /// Allocates a new replay log with fixed frame `capacity` (`1..=MAX_REPLAY_FRAMES`).
    pub fn new(header: ReplayHeader, capacity: usize) -> Result<Self, ReplayError> {
        header.validate()?;
        validate_log_capacity(capacity)?;
        Ok(Self {
            header,
            capacity,
            frames: Vec::with_capacity(capacity),
        })
    }

    /// Returns the validated replay header.
    #[inline]
    pub const fn header(&self) -> &ReplayHeader {
        &self.header
    }

    /// Returns the fixed pre-allocated frame capacity.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the number of frames currently recorded.
    #[inline]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Returns `true` if no frames have been recorded.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Returns all recorded frames as a contiguous slice in non-decreasing tick order.
    #[inline]
    pub fn frames(&self) -> &[ReplayFrame] {
        &self.frames
    }

    /// Returns a reference to the frame at `index`, or `None` if out of bounds.
    #[inline]
    pub fn get_frame(&self, index: usize) -> Option<&ReplayFrame> {
        self.frames.get(index)
    }

    /// Appends one validated frame without allocating heap memory.
    ///
    /// Enforces `len < capacity`, non-decreasing `tick`, no duplicate `(tick, player_id)`,
    /// and at most `header.max_players` frames per tick. Leaves the log untouched on `Err`.
    pub fn push_frame(&mut self, frame: ReplayFrame) -> Result<(), ReplayError> {
        self.header.validate()?;
        frame.validate()?;
        if self.frames.len() >= self.capacity {
            return Err(ReplayError::LogFull);
        }
        if let Some(last) = self.frames.last() {
            if frame.tick < last.tick {
                return Err(ReplayError::NonMonotonicTick);
            }
            if frame.tick == last.tick {
                let mut same_tick_count = 0_usize;
                for existing in self.frames.iter().rev() {
                    if existing.tick != frame.tick {
                        break;
                    }
                    if existing.player_id == frame.player_id {
                        return Err(ReplayError::DuplicateTickPlayer);
                    }
                    same_tick_count += 1;
                }
                if same_tick_count >= usize::from(self.header.max_players) {
                    return Err(ReplayError::TooManyPlayersForTick);
                }
            }
        }
        self.frames.push(frame);
        Ok(())
    }

    /// Returns the contiguous slice of frames recorded for `tick` in `O(log N)` with zero allocation.
    pub fn frames_for_tick(&self, tick: u64) -> &[ReplayFrame] {
        let start = self.frames.partition_point(|f| f.tick < tick);
        let end = start + self.frames[start..].partition_point(|f| f.tick <= tick);
        &self.frames[start..end]
    }

    /// Clears all recorded frames while retaining the pre-allocated buffer (`0` heap alloc).
    #[inline]
    pub fn clear_reset(&mut self) {
        self.frames.clear();
    }

    /// Validates `new_header`, replaces the log header, and clears all frames without reallocating.
    pub fn reset_with_header(&mut self, new_header: ReplayHeader) -> Result<(), ReplayError> {
        new_header.validate()?;
        self.header = new_header;
        self.frames.clear();
        Ok(())
    }

    /// Computes the exact binary wire size (header + frames + SHA-256 trailer) if within `MAX_WIRE_BYTES`.
    pub fn encoded_size(&self) -> Result<usize, ReplayError> {
        self.header.validate()?;
        let mut payload_len = HEADER_WIRE_BYTES;
        for frame in &self.frames {
            payload_len = payload_len
                .checked_add(frame.wire_len())
                .ok_or(ReplayError::PayloadTooLarge)?;
        }
        let wire_len = payload_len
            .checked_add(DIGEST_BYTES)
            .ok_or(ReplayError::PayloadTooLarge)?;
        if wire_len > MAX_WIRE_BYTES {
            return Err(ReplayError::PayloadTooLarge);
        }
        Ok(wire_len)
    }

    /// Encodes the replay log into `out` in strict little-endian `GRC1` v1 format with trailing SHA-256.
    ///
    /// Leaves `out` completely untouched on any error.
    pub fn encode_replay_into(&self, out: &mut [u8]) -> Result<usize, ReplayError> {
        encode_replay_into(self, out)
    }
}

/// Encodes `log` into `out` with zero heap allocations and trailing SHA-256 integrity trailer.
///
/// Validates header, total wire size (`<= MAX_WIRE_BYTES`), and destination slice length
/// before modifying any byte of `out`.
pub fn encode_replay_into(log: &ReplayLog, out: &mut [u8]) -> Result<usize, ReplayError> {
    let wire_len = log.encoded_size()?;
    if out.len() < wire_len {
        return Err(ReplayError::BufferTooSmall);
    }
    let frame_count = u32::try_from(log.frames.len()).map_err(|_| ReplayError::PayloadTooLarge)?;
    let payload_len = wire_len - DIGEST_BYTES;

    let header = &log.header;
    out[0..4].copy_from_slice(&header.magic);
    out[4..6].copy_from_slice(&header.format_version.to_le_bytes());
    out[6..10].copy_from_slice(&header.game_id.to_le_bytes());
    out[10..18].copy_from_slice(&header.seed.to_le_bytes());
    out[18..26].copy_from_slice(&header.fixed_dt_ns.to_le_bytes());
    out[26] = header.max_players;
    out[27..59].copy_from_slice(&header.initial_state_sha256);
    out[59..63].copy_from_slice(&frame_count.to_le_bytes());

    let mut cursor = HEADER_WIRE_BYTES;
    for frame in &log.frames {
        cursor = write_frame_at(out, cursor, frame)?;
    }
    if cursor != payload_len {
        return Err(ReplayError::PayloadTooLarge);
    }

    let digest = hash_bytes_sha256(&out[..payload_len])?;
    out[payload_len..wire_len].copy_from_slice(&digest);
    Ok(wire_len)
}

fn write_frame_at(out: &mut [u8], start: usize, frame: &ReplayFrame) -> Result<usize, ReplayError> {
    frame.validate()?;
    let frame_len = frame.wire_len();
    let end = start
        .checked_add(frame_len)
        .ok_or(ReplayError::PayloadTooLarge)?;
    if end > out.len() {
        return Err(ReplayError::BufferTooSmall);
    }

    out[start..start + 8].copy_from_slice(&frame.tick.to_le_bytes());
    out[start + 8..start + 12].copy_from_slice(&frame.player_id.to_le_bytes());
    out[start + 12..start + 20].copy_from_slice(&frame.buttons_mask.to_le_bytes());

    let axes_start = start + 20;
    let axes_end = axes_start + AXIS_COUNT * 2;
    for (dst, &axis) in out[axes_start..axes_end]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(frame.axes.iter())
    {
        *dst = axis.to_le_bytes();
    }

    match frame.state_digest_sha256 {
        Some(ref digest) => {
            out[axes_end] = 1;
            out[axes_end + 1..end].copy_from_slice(digest);
        }
        None => {
            out[axes_end] = 0;
        }
    }
    Ok(end)
}

fn read_u16_le(slice: &[u8]) -> Result<u16, ReplayError> {
    let bytes: [u8; 2] = slice.try_into().map_err(|_| ReplayError::TruncatedInput)?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32_le(slice: &[u8]) -> Result<u32, ReplayError> {
    let bytes: [u8; 4] = slice.try_into().map_err(|_| ReplayError::TruncatedInput)?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64_le(slice: &[u8]) -> Result<u64, ReplayError> {
    let bytes: [u8; 8] = slice.try_into().map_err(|_| ReplayError::TruncatedInput)?;
    Ok(u64::from_le_bytes(bytes))
}

fn read_digest_32(slice: &[u8]) -> Result<[u8; DIGEST_BYTES], ReplayError> {
    slice.try_into().map_err(|_| ReplayError::TruncatedInput)
}

fn parse_header(payload: &[u8]) -> Result<(ReplayHeader, usize), ReplayError> {
    if payload.len() < HEADER_WIRE_BYTES {
        return Err(ReplayError::TruncatedInput);
    }
    let magic: [u8; 4] = payload[0..4]
        .try_into()
        .map_err(|_| ReplayError::TruncatedInput)?;
    let format_version = read_u16_le(&payload[4..6])?;
    let game_id = read_u32_le(&payload[6..10])?;
    let seed = read_u64_le(&payload[10..18])?;
    let fixed_dt_ns = read_u64_le(&payload[18..26])?;
    let max_players = payload[26];
    let initial_state_sha256 = read_digest_32(&payload[27..59])?;
    let frame_count = read_u32_le(&payload[59..63])? as usize;

    let header = ReplayHeader {
        magic,
        format_version,
        game_id,
        seed,
        fixed_dt_ns,
        max_players,
        initial_state_sha256,
    };
    header.validate()?;
    Ok((header, frame_count))
}

fn parse_frame_at(payload: &[u8], start: usize) -> Result<(ReplayFrame, usize), ReplayError> {
    let base_end = start
        .checked_add(BASE_FRAME_WIRE_BYTES)
        .ok_or(ReplayError::TruncatedInput)?;
    if base_end > payload.len() {
        return Err(ReplayError::TruncatedInput);
    }

    let tick = read_u64_le(&payload[start..start + 8])?;
    let player_id = read_u32_le(&payload[start + 8..start + 12])?;
    let buttons_mask = read_u64_le(&payload[start + 12..start + 20])?;

    let axes_start = start + 20;
    let axes_end = axes_start + AXIS_COUNT * 2;
    let mut axes = [0_i16; AXIS_COUNT];
    for (dst, pair) in axes
        .iter_mut()
        .zip(payload[axes_start..axes_end].as_chunks::<2>().0.iter())
    {
        let val = i16::from_le_bytes(*pair);
        validate_axis_level(val)?;
        *dst = val;
    }

    let tag = payload[axes_end];
    let (state_digest_sha256, next_offset) = match tag {
        0 => (None, base_end),
        1 => {
            let full_end = base_end
                .checked_add(DIGEST_BYTES)
                .ok_or(ReplayError::TruncatedInput)?;
            if full_end > payload.len() {
                return Err(ReplayError::TruncatedInput);
            }
            let digest = read_digest_32(&payload[base_end..full_end])?;
            (Some(digest), full_end)
        }
        _ => return Err(ReplayError::CorruptFrameEncoding),
    };

    Ok((
        ReplayFrame {
            tick,
            player_id,
            buttons_mask,
            axes,
            state_digest_sha256,
        },
        next_offset,
    ))
}

/// Decodes and authenticates a `GRC1` v1 wire payload into `out_log` with zero heap allocation.
///
/// Validation is strictly fail-closed and atomic:
/// 1. Wire length is bounded to `MIN_WIRE_BYTES..=MAX_WIRE_BYTES`.
/// 2. The trailing 32-byte SHA-256 checksum is verified before parsing payload fields (`CWE-345`).
/// 3. Header bounds, frame count vs `out_log.capacity()`, frame encodings, axis bounds,
///    monotonic non-decreasing ticks, per-tick player limits, unique `(tick, player_id)`,
///    and exact byte-length consumption (no trailing garbage) are all verified before mutating `out_log`.
///
/// On any `Err`, `out_log` is left completely untouched.
pub fn decode_replay_into(bytes: &[u8], out_log: &mut ReplayLog) -> Result<(), ReplayError> {
    validate_wire_size(bytes.len())?;

    let payload_len = bytes.len() - DIGEST_BYTES;
    let payload = &bytes[..payload_len];
    let trailer = read_digest_32(&bytes[payload_len..])?;
    let actual_digest = hash_bytes_sha256(payload)?;
    if !constant_time_eq_32(&actual_digest, &trailer) {
        return Err(ReplayError::ChecksumMismatch);
    }

    let (header, frame_count) = parse_header(payload)?;
    if frame_count > MAX_REPLAY_FRAMES {
        return Err(ReplayError::InvalidCapacity);
    }
    if frame_count > out_log.capacity() {
        return Err(ReplayError::LogFull);
    }

    let min_payload_len = frame_count
        .checked_mul(BASE_FRAME_WIRE_BYTES)
        .and_then(|n| HEADER_WIRE_BYTES.checked_add(n))
        .ok_or(ReplayError::PayloadTooLarge)?;
    if payload.len() < min_payload_len {
        return Err(ReplayError::TruncatedInput);
    }

    // Pass 1: validate every frame, monotonic tick order, unique (tick, player_id), and exact length.
    let mut offset = HEADER_WIRE_BYTES;
    let mut prev_tick: Option<u64> = None;
    let mut seen_players = [0_u32; MAX_PLAYERS as usize];
    let mut seen_count = 0_usize;

    for _ in 0..frame_count {
        let (frame, next_offset) = parse_frame_at(payload, offset)?;
        match prev_tick {
            Some(pt) if frame.tick < pt => return Err(ReplayError::NonMonotonicTick),
            Some(pt) if frame.tick == pt => {
                if seen_players[..seen_count].contains(&frame.player_id) {
                    return Err(ReplayError::DuplicateTickPlayer);
                }
                if seen_count >= usize::from(header.max_players) {
                    return Err(ReplayError::TooManyPlayersForTick);
                }
                seen_players[seen_count] = frame.player_id;
                seen_count += 1;
            }
            _ => {
                prev_tick = Some(frame.tick);
                seen_players[0] = frame.player_id;
                seen_count = 1;
            }
        }
        offset = next_offset;
    }

    if offset != payload.len() {
        return Err(ReplayError::TrailingBytes);
    }

    // Pass 2: atomic commit into pre-allocated destination (zero heap allocations, infallible).
    out_log.header = header;
    out_log.frames.clear();
    let mut commit_offset = HEADER_WIRE_BYTES;
    for _ in 0..frame_count {
        let (frame, next_offset) = parse_frame_at(payload, commit_offset)?;
        out_log.frames.push(frame);
        commit_offset = next_offset;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CheckpointSlotMeta {
    occupied: bool,
    tick: u64,
    payload_len: usize,
    payload_sha256: [u8; DIGEST_BYTES],
}

impl CheckpointSlotMeta {
    const fn empty() -> Self {
        Self {
            occupied: false,
            tick: 0,
            payload_len: 0,
            payload_sha256: [0; DIGEST_BYTES],
        }
    }
}

/// Metadata summary returned when querying, verifying, or loading a checkpoint slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckpointInfo {
    /// Ring slot index in `0..max_slots`.
    pub slot_index: usize,
    /// Simulation tick at which this checkpoint was captured.
    pub tick: u64,
    /// Exact payload length in bytes (`<= max_payload_bytes`).
    pub payload_len: usize,
    /// FIPS 180-4 SHA-256 digest of the checkpoint payload bytes.
    pub payload_sha256: [u8; DIGEST_BYTES],
}

/// Pre-allocated fixed-slot, flat-buffer checkpoint ring with SHA-256 integrity sealing.
///
/// Stores up to `max_slots <= MAX_CHECKPOINTS` (`64`) checkpoints of up to
/// `max_payload_bytes <= MAX_CHECKPOINT_BYTES` (`262_144`) bytes each inside one flat
/// pre-allocated buffer. All runtime operations (`save_checkpoint`, `load_checkpoint_into`,
/// `latest_at_or_before`, `verify_checkpoint`, `truncate_after`, `clear_reset`) execute with
/// zero heap allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckpointStore {
    max_slots: usize,
    max_payload_bytes: usize,
    slots: Vec<CheckpointSlotMeta>,
    buffer: Vec<u8>,
    write_cursor: usize,
    count: usize,
}

impl CheckpointStore {
    /// Pre-allocates a checkpoint ring of `max_slots` slots, each up to `max_payload_bytes`.
    ///
    /// # Errors
    /// Returns [`ReplayError::InvalidCapacity`] if `max_slots` is outside `1..=MAX_CHECKPOINTS`
    /// or `max_payload_bytes` is outside `1..=MAX_CHECKPOINT_BYTES`.
    pub fn new(max_slots: usize, max_payload_bytes: usize) -> Result<Self, ReplayError> {
        validate_checkpoint_config(max_slots, max_payload_bytes)?;
        let total_bytes = max_slots
            .checked_mul(max_payload_bytes)
            .ok_or(ReplayError::PayloadTooLarge)?;
        Ok(Self {
            max_slots,
            max_payload_bytes,
            slots: vec![CheckpointSlotMeta::empty(); max_slots],
            buffer: vec![0_u8; total_bytes],
            write_cursor: 0,
            count: 0,
        })
    }

    /// Returns the configured slot count (`1..=MAX_CHECKPOINTS`).
    #[inline]
    pub const fn max_slots(&self) -> usize {
        self.max_slots
    }

    /// Returns the configured maximum bytes per checkpoint slot (`1..=MAX_CHECKPOINT_BYTES`).
    #[inline]
    pub const fn max_payload_bytes(&self) -> usize {
        self.max_payload_bytes
    }

    /// Returns the number of currently occupied checkpoint slots.
    #[inline]
    pub const fn len(&self) -> usize {
        self.count
    }

    /// Returns `true` when no checkpoint slots are occupied.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn slot_slice(&self, slot_index: usize, payload_len: usize) -> Result<&[u8], ReplayError> {
        let offset = slot_index
            .checked_mul(self.max_payload_bytes)
            .ok_or(ReplayError::CheckpointCorrupt)?;
        let end = offset
            .checked_add(payload_len)
            .ok_or(ReplayError::CheckpointCorrupt)?;
        self.buffer
            .get(offset..end)
            .ok_or(ReplayError::CheckpointCorrupt)
    }

    /// Saves `payload` for `tick` into the next ring slot, sealing it with SHA-256 (`0` alloc).
    ///
    /// Returns the written `slot_index`. Leaves the ring untouched if `payload.len() > max_payload_bytes`.
    pub fn save_checkpoint(&mut self, tick: u64, payload: &[u8]) -> Result<usize, ReplayError> {
        validate_checkpoint_payload(payload.len(), self.max_payload_bytes)?;
        let digest = hash_bytes_sha256(payload)?;
        self.write_slot(tick, payload, digest)
    }

    /// Saves `payload` only after confirming its SHA-256 matches `expected_sha256` (`0` alloc).
    pub fn import_checkpoint_checked(
        &mut self,
        tick: u64,
        expected_sha256: &[u8; DIGEST_BYTES],
        payload: &[u8],
    ) -> Result<usize, ReplayError> {
        validate_checkpoint_payload(payload.len(), self.max_payload_bytes)?;
        let actual_digest = hash_bytes_sha256(payload)?;
        if !constant_time_eq_32(&actual_digest, expected_sha256) {
            return Err(ReplayError::CheckpointCorrupt);
        }
        self.write_slot(tick, payload, actual_digest)
    }

    fn write_slot(
        &mut self,
        tick: u64,
        payload: &[u8],
        digest: [u8; DIGEST_BYTES],
    ) -> Result<usize, ReplayError> {
        let slot_index = self.write_cursor;
        let offset = slot_index
            .checked_mul(self.max_payload_bytes)
            .ok_or(ReplayError::PayloadTooLarge)?;
        let end = offset
            .checked_add(payload.len())
            .ok_or(ReplayError::PayloadTooLarge)?;
        let dst = self
            .buffer
            .get_mut(offset..end)
            .ok_or(ReplayError::CheckpointTooLarge)?;
        dst.copy_from_slice(payload);

        let was_occupied = self.slots[slot_index].occupied;
        self.slots[slot_index] = CheckpointSlotMeta {
            occupied: true,
            tick,
            payload_len: payload.len(),
            payload_sha256: digest,
        };
        self.write_cursor = (self.write_cursor + 1) % self.max_slots;
        if !was_occupied {
            self.count += 1;
        }
        Ok(slot_index)
    }

    /// Recomputes SHA-256 over the stored bytes in `slot_index` and verifies integrity (`0` alloc).
    pub fn verify_checkpoint(&self, slot_index: usize) -> Result<CheckpointInfo, ReplayError> {
        let meta = self
            .slots
            .get(slot_index)
            .copied()
            .ok_or(ReplayError::CheckpointNotFound)?;
        if !meta.occupied {
            return Err(ReplayError::CheckpointNotFound);
        }
        if meta.payload_len > self.max_payload_bytes {
            return Err(ReplayError::CheckpointCorrupt);
        }
        let bytes = self.slot_slice(slot_index, meta.payload_len)?;
        let actual = hash_bytes_sha256(bytes)?;
        if !constant_time_eq_32(&actual, &meta.payload_sha256) {
            return Err(ReplayError::CheckpointCorrupt);
        }
        Ok(CheckpointInfo {
            slot_index,
            tick: meta.tick,
            payload_len: meta.payload_len,
            payload_sha256: meta.payload_sha256,
        })
    }

    /// Verifies SHA-256 integrity of `slot_index` and copies its payload into `out_buf` (`0` alloc).
    ///
    /// Leaves `out_buf` completely untouched if the slot is missing, corrupted, or `out_buf` is too small.
    pub fn load_checkpoint_into(
        &self,
        slot_index: usize,
        out_buf: &mut [u8],
    ) -> Result<CheckpointInfo, ReplayError> {
        let info = self.verify_checkpoint(slot_index)?;
        if out_buf.len() < info.payload_len {
            return Err(ReplayError::BufferTooSmall);
        }
        let bytes = self.slot_slice(slot_index, info.payload_len)?;
        out_buf[..info.payload_len].copy_from_slice(bytes);
        Ok(info)
    }

    /// Verifies both internal integrity and an externally pinned `expected_sha256` before copying.
    ///
    /// Leaves `out_buf` untouched on any error.
    pub fn load_checkpoint_checked_into(
        &self,
        slot_index: usize,
        expected_sha256: &[u8; DIGEST_BYTES],
        out_buf: &mut [u8],
    ) -> Result<CheckpointInfo, ReplayError> {
        let info = self.verify_checkpoint(slot_index)?;
        if !constant_time_eq_32(&info.payload_sha256, expected_sha256) {
            return Err(ReplayError::CheckpointCorrupt);
        }
        if out_buf.len() < info.payload_len {
            return Err(ReplayError::BufferTooSmall);
        }
        let bytes = self.slot_slice(slot_index, info.payload_len)?;
        out_buf[..info.payload_len].copy_from_slice(bytes);
        Ok(info)
    }

    /// Finds the newest occupied checkpoint with `tick <= target_tick` (`0` alloc).
    ///
    /// Among slots with equal maximum `tick <= target_tick`, the most recently written slot wins.
    pub fn latest_at_or_before(&self, target_tick: u64) -> Option<CheckpointInfo> {
        let mut best: Option<CheckpointInfo> = None;
        for step in 1..=self.max_slots {
            let slot_index = (self.write_cursor + self.max_slots - step) % self.max_slots;
            let meta = self.slots[slot_index];
            if !meta.occupied || meta.tick > target_tick {
                continue;
            }
            let replace = match best {
                None => true,
                Some(ref current) => meta.tick > current.tick,
            };
            if replace {
                best = Some(CheckpointInfo {
                    slot_index,
                    tick: meta.tick,
                    payload_len: meta.payload_len,
                    payload_sha256: meta.payload_sha256,
                });
            }
        }
        best
    }

    /// Finds `latest_at_or_before(target_tick)` and verifies + copies its payload into `out_buf`.
    ///
    /// Leaves `out_buf` untouched on any error.
    pub fn load_latest_at_or_before_into(
        &self,
        target_tick: u64,
        out_buf: &mut [u8],
    ) -> Result<CheckpointInfo, ReplayError> {
        let info = self
            .latest_at_or_before(target_tick)
            .ok_or(ReplayError::CheckpointNotFound)?;
        self.load_checkpoint_into(info.slot_index, out_buf)
    }

    /// Invalidates all occupied checkpoints with `tick > max_tick` (for rollback discard, `0` alloc).
    pub fn truncate_after(&mut self, max_tick: u64) {
        let mut remaining = 0_usize;
        for slot in &mut self.slots {
            if slot.occupied && slot.tick > max_tick {
                *slot = CheckpointSlotMeta::empty();
            } else if slot.occupied {
                remaining += 1;
            }
        }
        self.count = remaining;
    }

    /// Clears all checkpoint metadata while retaining the flat pre-allocated buffer (`0` alloc).
    pub fn clear_reset(&mut self) {
        for slot in &mut self.slots {
            *slot = CheckpointSlotMeta::empty();
        }
        self.write_cursor = 0;
        self.count = 0;
    }
}

#[cfg(test)]
mod internal_integrity_tests {
    use super::*;

    #[test]
    fn checkpoint_ram_bit_flip_detected_and_out_buf_preserved() {
        let mut store = match CheckpointStore::new(4, 64) {
            Ok(s) => s,
            Err(e) => {
                assert_eq!(Err::<(), ReplayError>(e), Ok(()));
                return;
            }
        };
        let payload = b"deterministic-world-state-tick-42";
        let slot = match store.save_checkpoint(42, payload) {
            Ok(s) => s,
            Err(e) => {
                assert_eq!(Err::<(), ReplayError>(e), Ok(()));
                return;
            }
        };

        // Flip a single bit inside the private flat buffer (simulating RAM corruption).
        let offset = slot * store.max_payload_bytes();
        store.buffer[offset + 5] ^= 0x01;

        assert_eq!(
            store.verify_checkpoint(slot),
            Err(ReplayError::CheckpointCorrupt)
        );

        let mut out_buf = [0xAA_u8; 64];
        let snapshot = out_buf;
        assert_eq!(
            store.load_checkpoint_into(slot, &mut out_buf),
            Err(ReplayError::CheckpointCorrupt)
        );
        assert_eq!(out_buf, snapshot);
    }
}
