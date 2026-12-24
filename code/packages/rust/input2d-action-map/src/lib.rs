//! # Pure-Integer 2D Action-Binding Table, Edge/Buffer Semantics & `GIN1` Codec (`input2d-action-map`, `ITEM-45`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer (zero `f32`, zero `f64`, zero `libm`), zero-heap-allocation
//! deterministic 2D input action mapper, frame-accurate edge/buffer/coyote tracker,
//! and canonical little-endian `GIN1` binary frame/stream codec.
//!
//! ## Architectural Overview
//!
//! ```text
//!   ActionMap (stack-allocated, Copy, 0 B heap allocation)
//!     ├── bindings: [Binding; MAX_BINDINGS = 64]  (canonical sorted (action, code))
//!     ├── curr_mask / prev_mask: u32              (32-bit masks for ActionId 0..32)
//!     ├── held_ticks: [u32; MAX_ACTIONS = 32]     (saturating at u32::MAX, CWE-190)
//!     ├── last_pressed_tick / last_released_tick  (checked_sub age queries)
//!     └── buffered_consumed: u32                  (one-shot jump/action buffer bitmask)
//!
//!   Hot Paths (0 B heap allocation):
//!     ├── bind / unbind                           -> O(MAX_BINDINGS) canonical table
//!     ├── step(&[RawCode], tick) / step_mask(...) -> atomic validation + edge update
//!     ├── is_down / just_pressed / just_released  -> O(1) bitmask queries
//!     ├── consume_buffered(action, buffer_ticks)  -> checked_sub age <= buffer_ticks
//!     ├── coyote_window(grounded, last, now, win) -> pure-integer checked_sub window
//!     ├── axis4 / axis8(up, down, left, right)    -> digital i8 (-1..=1) extraction
//!     └── input_digest()                          -> FIPS 180-4 SHA-256 state digest
//!
//!   Canonical LE Codec `GIN1` (0 B heap allocation):
//!     ├── encode_frame / decode_frame             -> 52..=4096 B w/ trailing SHA-256
//!     └── encode_stream / decode_stream           -> <= 4096 frames, atomic dst on err
//! ```
//!
//! ## Action Edge & Buffer Truth Table
//!
//! | `prev` | `curr` | `is_down` | `just_pressed` | `just_released` | `held_ticks` |
//! |---:|---:|---:|---:|---:|---|
//! | `0` | `0` | `false` | `false` | `false` | `0` |
//! | `0` | `1` | `true` | `true` | `false` | `1` (resets buffer consumed bit) |
//! | `1` | `1` | `true` | `false` | `false` | `prev.saturating_add(1)` |
//! | `1` | `0` | `false` | `false` | `true` | `0` |
//!
//! ## Digital Directional Axis Extraction (`axis8` & `axis4`)
//!
//! Uses 2D screen/pixel coordinates: `left = -1`, `right = +1`, `up = -1`, `down = +1`.
//! Simultaneous opposite inputs (`left && right` or `up && down`) cancel cleanly to `0`.
//! In `axis4`, if both `x != 0` and `y != 0`, horizontal takes deterministic priority
//! (`Axis2D { x, y: 0 }`) so `|x| + |y| <= 1`.
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero `f32`/`f64`/`libm`.
//! * **Zero-Allocation (`VER07`):** Every type and method operates in **0 B** of heap
//!   allocation.
//! * **Atomic Destination Preservation:** `decode_frame` and `decode_stream` validate
//!   all headers, bounds, and SHA-256 trailers before writing to `dst`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::Sha256Hasher;

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum number of logical actions (`ActionId` in `0..MAX_ACTIONS`).
pub const MAX_ACTIONS: usize = 32;

/// Maximum number of `(ActionId, RawCode)` bindings in an [`ActionMap`] (`CWE-400`).
pub const MAX_BINDINGS: usize = 64;

/// Maximum permitted raw key/button code (`0..=4095`, `CWE-20`).
pub const MAX_RAW_CODE: u16 = 4095;

/// Maximum number of simultaneous pressed raw codes accepted per [`ActionMap::step`]
/// or encoded in a single [`InputFrame`] (`CWE-400`).
pub const MAX_PRESSED_CODES: usize = 64;

/// Maximum wire size in bytes of a single `GIN1` frame (`CWE-400`).
pub const MAX_FRAME_BYTES: usize = 4096;

/// Maximum number of frames permitted in a `GIN1` stream (`CWE-400` / `CWE-835`).
pub const MAX_STREAM_FRAMES: usize = 4096;

/// Canonical 4-byte magic header for `GIN1` frames.
pub const GIN1_MAGIC: [u8; 4] = *b"GIN1";

/// Current `GIN1` wire format version.
pub const GIN1_VERSION: u8 = 1;

/// Byte length of the fixed `GIN1` header (`magic + version + flags + count + reserved`).
pub const GIN1_HEADER_LEN: usize = 8;

/// Byte length of the fixed `GIN1` payload (`tick + action_mask + prev_mask`).
pub const GIN1_FIXED_PAYLOAD_LEN: usize = 12;

/// Byte length of the trailing SHA-256 checksum in a `GIN1` frame.
pub const GIN1_TRAILER_LEN: usize = 32;

/// Minimum wire size in bytes of a valid `GIN1` frame (`0` raw codes).
pub const GIN1_MIN_FRAME_LEN: usize = GIN1_HEADER_LEN + GIN1_FIXED_PAYLOAD_LEN + GIN1_TRAILER_LEN;

/// Domain separation prefix hashed into [`ActionMap::input_digest`].
const INPUT_DIGEST_DOMAIN: &[u8] = b"I2D-STATE-V1\0";

// ---------------------------------------------------------------------------
// Public Types & Errors
// ---------------------------------------------------------------------------

/// Logical action identifier (`0..MAX_ACTIONS`).
pub type ActionId = u8;

/// Raw hardware/virtual key or button code (`0..=MAX_RAW_CODE`).
pub type RawCode = u16;

/// Errors returned by `input2d-action-map` validation, binding, step, and codec operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    /// Action ID is `>= MAX_ACTIONS` (`32`).
    InvalidActionId,
    /// Raw key/button code exceeds `MAX_RAW_CODE` (`4095`).
    InvalidRawCode,
    /// Binding table already holds `MAX_BINDINGS` (`64`) entries.
    BindingTableFull,
    /// Pressed code slice or frame code count exceeds `MAX_PRESSED_CODES` (`64`).
    TooManyPressedCodes,
    /// `GIN1` frame header does not start with `b"GIN1"`.
    InvalidFrameMagic,
    /// `GIN1` frame version byte does not equal [`GIN1_VERSION`].
    InvalidFrameVersion,
    /// Input slice is shorter than the declared or minimum `GIN1` frame length.
    InvalidFrameLength,
    /// `GIN1` frame wire length exceeds [`MAX_FRAME_BYTES`] (`4096`).
    FrameTooLarge,
    /// Caller-supplied output buffer or destination slice is too small.
    BufferTooSmall,
    /// `GIN1` trailing SHA-256 checksum did not match the header + payload.
    ChecksumMismatch,
    /// Stream contains unexpected trailing bytes after the declared frame count.
    TrailingBytes,
    /// Stream frame count exceeds [`MAX_STREAM_FRAMES`] (`4096`).
    TooManyFrames,
    /// Frame reserved header byte is non-zero.
    NonCanonicalFrame,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidActionId => write!(f, "action id must be < {MAX_ACTIONS}"),
            Self::InvalidRawCode => write!(f, "raw code must be <= {MAX_RAW_CODE}"),
            Self::BindingTableFull => write!(f, "binding table full (max {MAX_BINDINGS})"),
            Self::TooManyPressedCodes => {
                write!(f, "pressed code count exceeds max {MAX_PRESSED_CODES}")
            }
            Self::InvalidFrameMagic => write!(f, "invalid GIN1 frame magic"),
            Self::InvalidFrameVersion => write!(f, "unsupported GIN1 frame version"),
            Self::InvalidFrameLength => write!(f, "invalid GIN1 frame length"),
            Self::FrameTooLarge => write!(f, "GIN1 frame exceeds {MAX_FRAME_BYTES} bytes"),
            Self::BufferTooSmall => write!(f, "destination buffer too small"),
            Self::ChecksumMismatch => write!(f, "GIN1 SHA-256 checksum mismatch"),
            Self::TrailingBytes => write!(f, "unexpected trailing bytes in GIN1 stream"),
            Self::TooManyFrames => write!(f, "stream frame count exceeds {MAX_STREAM_FRAMES}"),
            Self::NonCanonicalFrame => write!(f, "non-canonical GIN1 reserved header byte"),
        }
    }
}

impl std::error::Error for InputError {}

/// A single mapping from a raw key/button code to a logical [`ActionId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Binding {
    /// Logical action (`0..MAX_ACTIONS`).
    pub action: ActionId,
    /// Raw key/button code (`0..=MAX_RAW_CODE`).
    pub code: RawCode,
}

/// Digital 2D directional axis extracted from 4-way or 8-way actions.
///
/// Each component is strictly in `-1..=1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Axis2D {
    /// Horizontal axis: `-1` (left), `0` (neutral), `+1` (right).
    pub x: i8,
    /// Vertical axis: `-1` (up), `0` (neutral), `+1` (down).
    pub y: i8,
}

/// Fixed-capacity snapshot of a single input tick for `GIN1` serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputFrame {
    /// Monotonic simulation tick for this frame.
    pub tick: u32,
    /// Active logical action bitmask (`bit a == 1` iff action `a` is down).
    pub action_mask: u32,
    /// Previous tick's logical action bitmask for edge reconstruction.
    pub prev_mask: u32,
    /// Caller-defined frame flags byte.
    pub flags: u8,
    /// Number of valid entries in `raw_codes` (`0..=MAX_PRESSED_CODES`).
    pub raw_code_count: u8,
    /// Fixed-capacity array of raw pressed key/button codes.
    pub raw_codes: [RawCode; MAX_PRESSED_CODES],
}

impl Default for InputFrame {
    fn default() -> Self {
        Self::new()
    }
}

impl InputFrame {
    /// Creates an empty, zeroed [`InputFrame`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tick: 0,
            action_mask: 0,
            prev_mask: 0,
            flags: 0,
            raw_code_count: 0,
            raw_codes: [0; MAX_PRESSED_CODES],
        }
    }

    /// Returns the active slice of raw pressed codes in this frame.
    #[must_use]
    pub fn codes(&self) -> &[RawCode] {
        let len = usize::from(self.raw_code_count).min(MAX_PRESSED_CODES);
        &self.raw_codes[..len]
    }

    /// Validates and stores `codes` into `self.raw_codes` atomically.
    pub fn set_codes(&mut self, codes: &[RawCode]) -> Result<(), InputError> {
        if codes.len() > MAX_PRESSED_CODES {
            return Err(InputError::TooManyPressedCodes);
        }
        let mut idx = 0;
        while idx < codes.len() {
            validate_raw_code(codes[idx])?;
            idx += 1;
        }
        self.raw_codes = [0; MAX_PRESSED_CODES];
        let mut i = 0;
        while i < codes.len() {
            self.raw_codes[i] = codes[i];
            i += 1;
        }
        self.raw_code_count = codes.len() as u8;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Warrant Contract Validators
// ---------------------------------------------------------------------------

/// Validates that `action` is strictly less than [`MAX_ACTIONS`] (`32`).
pub const fn validate_action_id(action: ActionId) -> Result<bool, InputError> {
    if (action as usize) < MAX_ACTIONS {
        Ok(true)
    } else {
        Err(InputError::InvalidActionId)
    }
}

/// Validates that `code` is at most [`MAX_RAW_CODE`] (`4095`).
pub const fn validate_raw_code(code: RawCode) -> Result<bool, InputError> {
    if code <= MAX_RAW_CODE {
        Ok(true)
    } else {
        Err(InputError::InvalidRawCode)
    }
}

/// Validates that `count` is at most [`MAX_BINDINGS`] (`64`).
pub const fn validate_binding_count(count: usize) -> Result<bool, InputError> {
    if count <= MAX_BINDINGS {
        Ok(true)
    } else {
        Err(InputError::BindingTableFull)
    }
}

/// Validates that a `GIN1` frame wire length lies in `[GIN1_MIN_FRAME_LEN, MAX_FRAME_BYTES]`.
pub const fn validate_frame_len(len: usize) -> Result<bool, InputError> {
    if len < GIN1_MIN_FRAME_LEN {
        Err(InputError::InvalidFrameLength)
    } else if len > MAX_FRAME_BYTES {
        Err(InputError::FrameTooLarge)
    } else {
        Ok(true)
    }
}

/// Validates that a `GIN1` stream frame count is at most [`MAX_STREAM_FRAMES`] (`4096`).
pub const fn validate_stream_count(count: usize) -> Result<bool, InputError> {
    if count <= MAX_STREAM_FRAMES {
        Ok(true)
    } else {
        Err(InputError::TooManyFrames)
    }
}

// ---------------------------------------------------------------------------
// Pure-Integer Coyote Window Helper
// ---------------------------------------------------------------------------

/// Returns `true` if the entity is currently `grounded`, or if
/// `current_tick - last_grounded_tick <= coyote_ticks` using checked unsigned
/// subtraction (`CWE-190` safe at `u32::MAX` ticks).
///
/// If `current_tick < last_grounded_tick`, returns `false` without underflow.
#[must_use]
pub const fn coyote_window(
    grounded: bool,
    last_grounded_tick: u32,
    current_tick: u32,
    coyote_ticks: u32,
) -> bool {
    if grounded {
        return true;
    }
    match current_tick.checked_sub(last_grounded_tick) {
        Some(elapsed) => elapsed <= coyote_ticks,
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Fixed-Capacity ActionMap
// ---------------------------------------------------------------------------

/// Fixed-capacity, zero-allocation 2D action-binding table and frame-accurate
/// input edge/buffer state tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionMap {
    bindings: [Binding; MAX_BINDINGS],
    binding_count: u8,
    prev_mask: u32,
    curr_mask: u32,
    held_ticks: [u32; MAX_ACTIONS],
    last_pressed_tick: [u32; MAX_ACTIONS],
    has_pressed: u32,
    last_released_tick: [u32; MAX_ACTIONS],
    has_released: u32,
    buffered_consumed: u32,
    current_tick: u32,
}

impl Default for ActionMap {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionMap {
    /// Creates an empty [`ActionMap`] with zero bindings and zeroed state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bindings: [Binding { action: 0, code: 0 }; MAX_BINDINGS],
            binding_count: 0,
            prev_mask: 0,
            curr_mask: 0,
            held_ticks: [0; MAX_ACTIONS],
            last_pressed_tick: [0; MAX_ACTIONS],
            has_pressed: 0,
            last_released_tick: [0; MAX_ACTIONS],
            has_released: 0,
            buffered_consumed: 0,
            current_tick: 0,
        }
    }

    /// Removes all bindings from the table while preserving action state.
    pub fn clear_bindings(&mut self) {
        self.bindings = [Binding { action: 0, code: 0 }; MAX_BINDINGS];
        self.binding_count = 0;
    }

    /// Resets all edge, hold-duration, and buffer state while keeping bindings.
    pub fn reset_state(&mut self) {
        self.prev_mask = 0;
        self.curr_mask = 0;
        self.held_ticks = [0; MAX_ACTIONS];
        self.last_pressed_tick = [0; MAX_ACTIONS];
        self.has_pressed = 0;
        self.last_released_tick = [0; MAX_ACTIONS];
        self.has_released = 0;
        self.buffered_consumed = 0;
        self.current_tick = 0;
    }

    /// Returns the number of registered bindings (`0..=MAX_BINDINGS`).
    #[must_use]
    pub const fn binding_count(&self) -> usize {
        self.binding_count as usize
    }

    /// Returns the canonical sorted slice of registered bindings.
    #[must_use]
    pub fn bindings(&self) -> &[Binding] {
        let len = usize::from(self.binding_count).min(MAX_BINDINGS);
        &self.bindings[..len]
    }

    /// Registers a binding from `code` to `action`.
    ///
    /// Supports multiple raw codes bound to the same `action` (and multiple actions
    /// sharing a raw code). Duplicate `(action, code)` pairs are idempotent. Bindings
    /// are maintained in canonical `(action, code)` order so [`Self::input_digest`]
    /// is independent of registration order.
    pub fn bind(&mut self, action: ActionId, code: RawCode) -> Result<(), InputError> {
        validate_action_id(action)?;
        validate_raw_code(code)?;

        let count = usize::from(self.binding_count);
        let mut i = 0;
        while i < count {
            let b = self.bindings[i];
            if b.action == action && b.code == code {
                return Ok(());
            }
            i += 1;
        }

        if count >= MAX_BINDINGS {
            return Err(InputError::BindingTableFull);
        }

        // Insert in canonical (action, code) sorted order.
        let mut pos = count;
        while pos > 0 {
            let prev = self.bindings[pos - 1];
            if prev.action < action || (prev.action == action && prev.code <= code) {
                break;
            }
            self.bindings[pos] = prev;
            pos -= 1;
        }
        self.bindings[pos] = Binding { action, code };
        self.binding_count = (count + 1) as u8;
        Ok(())
    }

    /// Removes the `(action, code)` binding if present.
    ///
    /// Returns `Ok(true)` if removed, or `Ok(false)` if not found.
    pub fn unbind(&mut self, action: ActionId, code: RawCode) -> Result<bool, InputError> {
        validate_action_id(action)?;
        validate_raw_code(code)?;

        let count = usize::from(self.binding_count);
        let mut found = None;
        let mut i = 0;
        while i < count {
            let b = self.bindings[i];
            if b.action == action && b.code == code {
                found = Some(i);
                break;
            }
            i += 1;
        }

        let Some(idx) = found else {
            return Ok(false);
        };

        let mut j = idx;
        while j + 1 < count {
            self.bindings[j] = self.bindings[j + 1];
            j += 1;
        }
        self.bindings[count - 1] = Binding { action: 0, code: 0 };
        self.binding_count = (count - 1) as u8;
        Ok(true)
    }

    /// Advances the action state by one tick using a slice of currently pressed raw codes.
    ///
    /// Validates `pressed_codes.len() <= MAX_PRESSED_CODES` and every code `<= MAX_RAW_CODE`
    /// atomically before mutating any state.
    pub fn step(&mut self, pressed_codes: &[RawCode], tick: u32) -> Result<(), InputError> {
        if pressed_codes.len() > MAX_PRESSED_CODES {
            return Err(InputError::TooManyPressedCodes);
        }
        let mut idx = 0;
        while idx < pressed_codes.len() {
            validate_raw_code(pressed_codes[idx])?;
            idx += 1;
        }

        let count = usize::from(self.binding_count).min(MAX_BINDINGS);
        let mut next_mask = 0_u32;
        let mut bi = 0;
        while bi < count {
            let b = self.bindings[bi];
            let mut ci = 0;
            while ci < pressed_codes.len() {
                if pressed_codes[ci] == b.code {
                    next_mask |= 1_u32 << b.action;
                    break;
                }
                ci += 1;
            }
            bi += 1;
        }

        self.apply_next_mask(next_mask, tick);
        Ok(())
    }

    /// Advances the action state by one tick using a 64-bit raw key/button bitmask
    /// (for raw codes `0..64`).
    pub fn step_mask(&mut self, raw_mask: u64, tick: u32) {
        let count = usize::from(self.binding_count).min(MAX_BINDINGS);
        let mut next_mask = 0_u32;
        let mut bi = 0;
        while bi < count {
            let b = self.bindings[bi];
            if b.code < 64 && (raw_mask & (1_u64 << b.code)) != 0 {
                next_mask |= 1_u32 << b.action;
            }
            bi += 1;
        }
        self.apply_next_mask(next_mask, tick);
    }

    fn apply_next_mask(&mut self, next_mask: u32, tick: u32) {
        self.prev_mask = self.curr_mask;
        self.curr_mask = next_mask;
        self.current_tick = tick;

        let mut a = 0;
        while a < MAX_ACTIONS {
            let bit = 1_u32 << a;
            let was_down = (self.prev_mask & bit) != 0;
            let now_down = (self.curr_mask & bit) != 0;

            if now_down {
                if !was_down {
                    self.held_ticks[a] = 1;
                    self.last_pressed_tick[a] = tick;
                    self.has_pressed |= bit;
                    self.buffered_consumed &= !bit;
                } else {
                    self.held_ticks[a] = self.held_ticks[a].saturating_add(1);
                }
            } else {
                self.held_ticks[a] = 0;
                if was_down {
                    self.last_released_tick[a] = tick;
                    self.has_released |= bit;
                }
            }
            a += 1;
        }
    }

    /// Returns `true` if `action` is currently held down.
    pub const fn is_down(&self, action: ActionId) -> Result<bool, InputError> {
        if let Err(e) = validate_action_id(action) {
            return Err(e);
        }
        Ok((self.curr_mask & (1_u32 << action)) != 0)
    }

    /// Returns `true` if `action` transitioned from up to down on the most recent step.
    pub const fn just_pressed(&self, action: ActionId) -> Result<bool, InputError> {
        if let Err(e) = validate_action_id(action) {
            return Err(e);
        }
        let bit = 1_u32 << action;
        Ok((self.curr_mask & bit) != 0 && (self.prev_mask & bit) == 0)
    }

    /// Returns `true` if `action` transitioned from down to up on the most recent step.
    pub const fn just_released(&self, action: ActionId) -> Result<bool, InputError> {
        if let Err(e) = validate_action_id(action) {
            return Err(e);
        }
        let bit = 1_u32 << action;
        Ok((self.curr_mask & bit) == 0 && (self.prev_mask & bit) != 0)
    }

    /// Returns the number of consecutive ticks `action` has been held down
    /// (saturating at `u32::MAX`, `CWE-190` safe).
    pub const fn held_ticks(&self, action: ActionId) -> Result<u32, InputError> {
        if let Err(e) = validate_action_id(action) {
            return Err(e);
        }
        Ok(self.held_ticks[action as usize])
    }

    /// Consumes a buffered press for `action` if it occurred within `buffer_ticks`
    /// of `current_tick` and has not already been consumed.
    ///
    /// Uses `checked_sub` so non-monotonic or `u32::MAX` ticks never underflow or
    /// wrap (`CWE-190`).
    pub fn consume_buffered(
        &mut self,
        action: ActionId,
        buffer_ticks: u32,
    ) -> Result<bool, InputError> {
        validate_action_id(action)?;
        let idx = usize::from(action);
        let bit = 1_u32 << action;

        if (self.has_pressed & bit) == 0 || (self.buffered_consumed & bit) != 0 {
            return Ok(false);
        }

        match self.current_tick.checked_sub(self.last_pressed_tick[idx]) {
            Some(age) if age <= buffer_ticks => {
                self.buffered_consumed |= bit;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Extracts an 8-way digital directional axis (`x`, `y` in `-1..=1`).
    ///
    /// Simultaneous opposite inputs cancel to `0`.
    pub fn axis8(
        &self,
        up: ActionId,
        down: ActionId,
        left: ActionId,
        right: ActionId,
    ) -> Result<Axis2D, InputError> {
        let up_down = i8::from(self.is_down(up)?);
        let down_down = i8::from(self.is_down(down)?);
        let left_down = i8::from(self.is_down(left)?);
        let right_down = i8::from(self.is_down(right)?);

        Ok(Axis2D {
            x: right_down - left_down,
            y: down_down - up_down,
        })
    }

    /// Extracts a 4-way cardinal directional axis (`|x| + |y| <= 1`, each in `-1..=1`).
    ///
    /// Simultaneous opposite inputs cancel to `0`. When both `x != 0` and `y != 0`,
    /// horizontal takes deterministic priority (`Axis2D { x, y: 0 }`).
    pub fn axis4(
        &self,
        up: ActionId,
        down: ActionId,
        left: ActionId,
        right: ActionId,
    ) -> Result<Axis2D, InputError> {
        let raw = self.axis8(up, down, left, right)?;
        if raw.x != 0 && raw.y != 0 {
            Ok(Axis2D { x: raw.x, y: 0 })
        } else {
            Ok(raw)
        }
    }

    /// Returns the most recent simulation tick passed to [`Self::step`] or [`Self::step_mask`].
    #[must_use]
    pub const fn current_tick(&self) -> u32 {
        self.current_tick
    }

    /// Returns the current 32-bit active action mask.
    #[must_use]
    pub const fn curr_mask(&self) -> u32 {
        self.curr_mask
    }

    /// Returns the previous tick's 32-bit active action mask.
    #[must_use]
    pub const fn prev_mask(&self) -> u32 {
        self.prev_mask
    }

    /// Captures the current action state and `pressed_codes` into an [`InputFrame`].
    pub fn to_frame(&self, pressed_codes: &[RawCode]) -> Result<InputFrame, InputError> {
        let mut frame = InputFrame::new();
        frame.tick = self.current_tick;
        frame.action_mask = self.curr_mask;
        frame.prev_mask = self.prev_mask;
        frame.set_codes(pressed_codes)?;
        Ok(frame)
    }

    /// Computes a deterministic FIPS 180-4 SHA-256 digest over the entire [`ActionMap`]
    /// configuration and frame state.
    #[must_use]
    pub fn input_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(INPUT_DIGEST_DOMAIN);
        hasher.update(&self.current_tick.to_le_bytes());
        hasher.update(&self.prev_mask.to_le_bytes());
        hasher.update(&self.curr_mask.to_le_bytes());
        hasher.update(&[self.binding_count]);

        let count = usize::from(self.binding_count).min(MAX_BINDINGS);
        let mut i = 0;
        while i < count {
            let b = self.bindings[i];
            hasher.update(&[b.action]);
            hasher.update(&b.code.to_le_bytes());
            i += 1;
        }

        let mut a = 0;
        while a < MAX_ACTIONS {
            hasher.update(&self.held_ticks[a].to_le_bytes());
            hasher.update(&self.last_pressed_tick[a].to_le_bytes());
            hasher.update(&self.last_released_tick[a].to_le_bytes());
            a += 1;
        }
        hasher.update(&self.has_pressed.to_le_bytes());
        hasher.update(&self.has_released.to_le_bytes());
        hasher.update(&self.buffered_consumed.to_le_bytes());
        hasher.digest()
    }
}

// ---------------------------------------------------------------------------
// Canonical Little-Endian `GIN1` Codec
// ---------------------------------------------------------------------------

/// Encodes `frame` into `out` using the canonical little-endian `GIN1` format
/// with a trailing 32-byte SHA-256 checksum.
///
/// Returns the number of bytes written (`GIN1_MIN_FRAME_LEN + 2 * raw_code_count`).
pub fn encode_frame(frame: &InputFrame, out: &mut [u8]) -> Result<usize, InputError> {
    let code_count = usize::from(frame.raw_code_count);
    if code_count > MAX_PRESSED_CODES {
        return Err(InputError::TooManyPressedCodes);
    }

    let mut i = 0;
    while i < code_count {
        validate_raw_code(frame.raw_codes[i])?;
        i += 1;
    }

    let total_len = GIN1_MIN_FRAME_LEN + 2 * code_count;
    validate_frame_len(total_len)?;
    if out.len() < total_len {
        return Err(InputError::BufferTooSmall);
    }

    out[0..4].copy_from_slice(&GIN1_MAGIC);
    out[4] = GIN1_VERSION;
    out[5] = frame.flags;
    out[6] = frame.raw_code_count;
    out[7] = 0;

    out[8..12].copy_from_slice(&frame.tick.to_le_bytes());
    out[12..16].copy_from_slice(&frame.action_mask.to_le_bytes());
    out[16..20].copy_from_slice(&frame.prev_mask.to_le_bytes());

    let mut cursor = GIN1_HEADER_LEN + GIN1_FIXED_PAYLOAD_LEN;
    let mut ci = 0;
    while ci < code_count {
        out[cursor..cursor + 2].copy_from_slice(&frame.raw_codes[ci].to_le_bytes());
        cursor += 2;
        ci += 1;
    }

    let mut hasher = Sha256Hasher::new();
    hasher.update(&out[..cursor]);
    let digest = hasher.digest();
    out[cursor..cursor + GIN1_TRAILER_LEN].copy_from_slice(&digest);

    Ok(total_len)
}

/// Decodes a single canonical `GIN1` frame from the prefix of `bytes` into `dst`.
///
/// Guarantees **atomic destination preservation**: if any header, length, bound,
/// or SHA-256 checksum check fails, `dst` is left completely untouched.
///
/// Returns the number of bytes consumed from `bytes`.
pub fn decode_frame(bytes: &[u8], dst: &mut InputFrame) -> Result<usize, InputError> {
    if bytes.len() < GIN1_MIN_FRAME_LEN {
        return Err(InputError::InvalidFrameLength);
    }
    if bytes[0..4] != GIN1_MAGIC {
        return Err(InputError::InvalidFrameMagic);
    }
    if bytes[4] != GIN1_VERSION {
        return Err(InputError::InvalidFrameVersion);
    }
    if bytes[7] != 0 {
        return Err(InputError::NonCanonicalFrame);
    }

    let code_count = usize::from(bytes[6]);
    if code_count > MAX_PRESSED_CODES {
        return Err(InputError::TooManyPressedCodes);
    }

    let total_len = GIN1_MIN_FRAME_LEN + 2 * code_count;
    validate_frame_len(total_len)?;
    if bytes.len() < total_len {
        return Err(InputError::InvalidFrameLength);
    }

    let payload_end = total_len - GIN1_TRAILER_LEN;
    let mut hasher = Sha256Hasher::new();
    hasher.update(&bytes[..payload_end]);
    let expected = hasher.digest();

    let mut diff = 0_u8;
    let mut di = 0;
    while di < GIN1_TRAILER_LEN {
        diff |= expected[di] ^ bytes[payload_end + di];
        di += 1;
    }
    if diff != 0 {
        return Err(InputError::ChecksumMismatch);
    }

    let mut tmp = InputFrame::new();
    tmp.flags = bytes[5];
    tmp.raw_code_count = bytes[6];
    tmp.tick = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    tmp.action_mask = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    tmp.prev_mask = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);

    let mut cursor = GIN1_HEADER_LEN + GIN1_FIXED_PAYLOAD_LEN;
    let mut ci = 0;
    while ci < code_count {
        let code = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        validate_raw_code(code)?;
        tmp.raw_codes[ci] = code;
        cursor += 2;
        ci += 1;
    }

    *dst = tmp;
    Ok(total_len)
}

/// Encodes up to [`MAX_STREAM_FRAMES`] (`4096`) frames into `out` as a `u32` LE
/// frame count followed by concatenated `GIN1` frames.
///
/// Returns the total number of bytes written.
pub fn encode_stream(frames: &[InputFrame], out: &mut [u8]) -> Result<usize, InputError> {
    validate_stream_count(frames.len())?;
    if out.len() < 4 {
        return Err(InputError::BufferTooSmall);
    }

    let count_u32 = frames.len() as u32;
    out[0..4].copy_from_slice(&count_u32.to_le_bytes());

    let mut offset = 4_usize;
    let mut i = 0;
    while i < frames.len() {
        let written = encode_frame(&frames[i], &mut out[offset..])?;
        offset += written;
        i += 1;
    }
    Ok(offset)
}

/// Decodes a bounded `GIN1` stream from `bytes` into `dst`.
///
/// Guarantees **atomic destination preservation**: performs a full validation pass
/// (including every frame's SHA-256 trailer and trailing-byte check) before
/// mutating any element of `dst`.
///
/// Returns the number of frames decoded.
pub fn decode_stream(bytes: &[u8], dst: &mut [InputFrame]) -> Result<usize, InputError> {
    if bytes.len() < 4 {
        return Err(InputError::InvalidFrameLength);
    }
    let frame_count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    validate_stream_count(frame_count)?;
    if frame_count > dst.len() {
        return Err(InputError::BufferTooSmall);
    }

    // Pass 1: validate every frame and verify no trailing bytes exist.
    let mut scratch = InputFrame::new();
    let mut offset = 4_usize;
    let mut i = 0;
    while i < frame_count {
        let consumed = decode_frame(&bytes[offset..], &mut scratch)?;
        offset += consumed;
        i += 1;
    }
    if offset != bytes.len() {
        return Err(InputError::TrailingBytes);
    }

    // Pass 2: all frames are valid and authenticated; write to dst.
    offset = 4_usize;
    i = 0;
    while i < frame_count {
        let consumed = decode_frame(&bytes[offset..], &mut dst[i])?;
        offset += consumed;
        i += 1;
    }
    Ok(frame_count)
}
