//! # Deterministic Branching Dialogue Graph & Quest VM (`dialogue-quest-vm`, `ITEM-41`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, 100% pure integer (zero `f32`/`f64`/`libm`),
//! zero-heap-allocation-hot-loop branching dialogue graph, quest flag/counter
//! store, and canonical `GDQ1` binary wire codec.
//!
//! ## Architectural Overview
//!
//! ```text
//!   [ DialogueGraph ]  (<= 256 nodes, <= 6 choices/node, <= 128B printable ASCII)
//!          +
//!   [ QuestState ]     (256-bit packed [u64; 4] flags + 64 i32 saturating counters)
//!          │
//!          ▼  DialogueRunner::start / available_choices / choose
//!   [ Deterministic VM ]  (atomic effect application, <= 16 auto_next hops)
//!          │
//!          ├──► state_digest() : SHA-256 over canonical LE flags + counters
//!          └──► GDQ1 Wire Codec: encode(&graph, &quest, buf) / decode(wire, &mut g, &mut q)
//! ```
//!
//! ## GDQ1 Canonical Little-Endian Wire Layout
//!
//! ```text
//!   Offset   Size   Field
//!   ──────   ────   ──────────────────────────────────────────────────────────
//!   0        4      magic          = b"GDQ1"
//!   4        2      version        = 1u16 (little-endian)
//!   6        2      reserved_flags = 0u16 (must be 0)
//!   8        2      node_count     = u16  (0..=256)
//!   10       2      reserved       = 0u16 (must be 0)
//!   12       32     quest_flags    = [u64; 4] little-endian
//!   44       256    quest_counters = [i32; 64] little-endian
//!   300      var    nodes[0..node_count]
//!   end-32   32     sha256_trailer = SHA-256(wire[0..end-32])
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, process, clock,
//!   environment, or thread access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero-Allocation Hot Path (`VER07`):** Only [`DialogueGraph::new`] and
//!   [`DialogueGraph::with_capacity`] allocate the backing `Vec`. `start`,
//!   `available_choices`, `choose`, `state_digest`, `encode`, and `decode`
//!   perform **0 B** of heap allocation.
//! * **Atomic Error Preservation (`CWE-20` / `CWE-345`):** Both
//!   [`DialogueRunner::choose`] and [`decode`] validate all preconditions,
//!   trailing SHA-256 integrity, bounds, and auto-hop limits before mutating
//!   any state, leaving destinations completely untouched on any `Err`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::{sha256, Sha256Hasher};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Maximum number of boolean quest flags (`256`, packed as `[u64; 4]`).
pub const MAX_FLAGS: usize = 256;

/// Maximum number of `i32` quest counters (`64`).
pub const MAX_COUNTERS: usize = 64;

/// Maximum number of nodes in a [`DialogueGraph`] (`256`, `CWE-400`).
pub const MAX_NODES: usize = 256;

/// Maximum number of choices per [`DialogueNode`] (`6`, `CWE-400`).
pub const MAX_CHOICES_PER_NODE: usize = 6;

/// Maximum number of effects per [`Choice`] step (`4`, `CWE-400`).
pub const MAX_EFFECTS_PER_STEP: usize = 4;

/// Maximum byte length of a [`FixedText`] string (`128`, `CWE-400` / `CWE-117`).
pub const MAX_TEXT_LEN: usize = 128;

/// Maximum consecutive `auto_next` hops allowed before trapping (`16`, `CWE-835`).
pub const MAX_AUTO_HOPS: usize = 16;

/// Four-byte magic prefix for the canonical `GDQ1` wire format.
pub const WIRE_MAGIC: [u8; 4] = *b"GDQ1";

/// Canonical `GDQ1` wire format version (`1`).
pub const WIRE_VERSION: u16 = 1;

/// Fixed byte size of the `GDQ1` wire header (`12` bytes).
pub const WIRE_HEADER_BYTES: usize = 12;

/// Fixed byte size of the serialized [`QuestState`] (`32 + 256 = 288` bytes).
pub const WIRE_QUEST_BYTES: usize = 32 + MAX_COUNTERS * 4;

/// Fixed byte size of the trailing SHA-256 wire integrity digest (`32` bytes).
pub const WIRE_TRAILER_BYTES: usize = 32;

/// Minimum valid `GDQ1` wire size (0-node graph + quest state + trailer = `332` bytes).
pub const MIN_WIRE_BYTES: usize = WIRE_HEADER_BYTES + WIRE_QUEST_BYTES + WIRE_TRAILER_BYTES;

/// Maximum encoded byte size of a single [`Choice`] (`163` bytes).
pub const MAX_CHOICE_WIRE_BYTES: usize =
    (1 + MAX_TEXT_LEN) + (1 + 5) + (1 + 2) + 1 + MAX_EFFECTS_PER_STEP * (1 + 5);

/// Maximum encoded byte size of a single [`DialogueNode`] (`1240` bytes).
pub const MAX_NODE_WIRE_BYTES: usize =
    (1 + MAX_TEXT_LEN) * 2 + 1 + (1 + 2) + MAX_CHOICES_PER_NODE * MAX_CHOICE_WIRE_BYTES;

/// Maximum valid `GDQ1` wire size (`317_772` bytes).
pub const MAX_WIRE_BYTES: usize = MIN_WIRE_BYTES + MAX_NODES * MAX_NODE_WIRE_BYTES;

/// Errors returned by [`QuestState`], [`DialogueGraph`], [`DialogueRunner`], and `GDQ1` codec operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogueError {
    /// Flag ID is `>= MAX_FLAGS` (`256`).
    InvalidFlagId,
    /// Counter ID is `>= MAX_COUNTERS` (`64`).
    InvalidCounterId,
    /// Node ID is `>= MAX_NODES` or `>= graph.node_count()`.
    InvalidNodeId,
    /// Choice index is out of range for the active node.
    InvalidChoiceIndex,
    /// Selected choice's [`Condition`] evaluated to `false`.
    ConditionNotMet,
    /// Text byte slice exceeds `MAX_TEXT_LEN` (`128`).
    TextTooLong,
    /// Text contains a byte outside printable ASCII `0x20..=0x7E` (`CWE-117`).
    InvalidTextByte,
    /// Graph node count or capacity exceeds `MAX_NODES` (`256`) or is `0` where invalid.
    NodeCapacityExceeded,
    /// Choice count exceeds `MAX_CHOICES_PER_NODE` (`6`).
    ChoiceCapacityExceeded,
    /// Effect count exceeds `MAX_EFFECTS_PER_STEP` (`4`).
    EffectCapacityExceeded,
    /// `auto_next` chain exceeded `MAX_AUTO_HOPS` (`16`, `CWE-835`).
    AutoHopLimitExceeded,
    /// `DialogueRunner` has no active node (`active_node == None`).
    NoActiveNode,
    /// Node specifies `auto_next: Some(_)` while also having `choice_count > 0`.
    AutoNextWithChoices,
    /// Caller-provided output buffer is too small for `encode`.
    BufferTooSmall,
    /// Wire payload does not begin with `GDQ1` magic.
    InvalidMagic,
    /// Wire payload specifies an unsupported format version.
    UnsupportedVersion,
    /// Wire header has non-zero reserved fields or invalid node capacity.
    InvalidWireHeader,
    /// Wire payload ended before all declared bytes were read.
    TruncatedWire,
    /// Wire payload contains trailing bytes beyond the declared structure.
    TrailingBytes,
    /// Trailing SHA-256 integrity digest failed verification (`CWE-345`).
    IntegrityCheckFailed,
    /// Wire payload contains an unrecognized [`Condition`] tag.
    InvalidConditionTag,
    /// Wire payload contains an unrecognized [`Effect`] tag.
    InvalidEffectTag,
    /// Wire payload contains an invalid `Option<u16>` tag (must be `0` or `1`).
    InvalidOptionalNodeTag,
    /// Wire length is outside `[MIN_WIRE_BYTES, MAX_WIRE_BYTES]`.
    InvalidWireLength,
}

impl fmt::Display for DialogueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFlagId => write!(f, "flag ID out of range (must be < {MAX_FLAGS})"),
            Self::InvalidCounterId => {
                write!(f, "counter ID out of range (must be < {MAX_COUNTERS})")
            }
            Self::InvalidNodeId => write!(f, "node ID out of range"),
            Self::InvalidChoiceIndex => write!(f, "choice index out of range"),
            Self::ConditionNotMet => write!(f, "choice condition evaluated to false"),
            Self::TextTooLong => write!(f, "text exceeds MAX_TEXT_LEN ({MAX_TEXT_LEN})"),
            Self::InvalidTextByte => {
                write!(
                    f,
                    "text contains non-printable ASCII byte outside 0x20..=0x7E"
                )
            }
            Self::NodeCapacityExceeded => {
                write!(f, "node capacity or count invalid (must be <= {MAX_NODES})")
            }
            Self::ChoiceCapacityExceeded => {
                write!(
                    f,
                    "choice count exceeds MAX_CHOICES_PER_NODE ({MAX_CHOICES_PER_NODE})"
                )
            }
            Self::EffectCapacityExceeded => {
                write!(
                    f,
                    "effect count exceeds MAX_EFFECTS_PER_STEP ({MAX_EFFECTS_PER_STEP})"
                )
            }
            Self::AutoHopLimitExceeded => {
                write!(
                    f,
                    "auto_next chain exceeded MAX_AUTO_HOPS ({MAX_AUTO_HOPS})"
                )
            }
            Self::NoActiveNode => write!(f, "no active dialogue node"),
            Self::AutoNextWithChoices => {
                write!(f, "dialogue node cannot have both choices and auto_next")
            }
            Self::BufferTooSmall => write!(f, "output buffer too small for GDQ1 wire"),
            Self::InvalidMagic => write!(f, "invalid GDQ1 wire magic"),
            Self::UnsupportedVersion => write!(f, "unsupported GDQ1 wire version"),
            Self::InvalidWireHeader => write!(f, "invalid GDQ1 wire header"),
            Self::TruncatedWire => write!(f, "truncated GDQ1 wire payload"),
            Self::TrailingBytes => write!(f, "trailing bytes in GDQ1 wire payload"),
            Self::IntegrityCheckFailed => write!(f, "GDQ1 SHA-256 integrity check failed"),
            Self::InvalidConditionTag => write!(f, "invalid GDQ1 condition tag"),
            Self::InvalidEffectTag => write!(f, "invalid GDQ1 effect tag"),
            Self::InvalidOptionalNodeTag => write!(f, "invalid GDQ1 optional node tag"),
            Self::InvalidWireLength => write!(f, "GDQ1 wire length out of bounds"),
        }
    }
}

impl std::error::Error for DialogueError {}

/// Warrant contract validator: checks `flag_id < MAX_FLAGS` (`256`).
pub const fn validate_flag_id(flag_id: u16) -> Result<bool, DialogueError> {
    if (flag_id as usize) < MAX_FLAGS {
        Ok(true)
    } else {
        Err(DialogueError::InvalidFlagId)
    }
}

/// Warrant contract validator: checks `counter_id < MAX_COUNTERS` (`64`).
pub const fn validate_counter_id(counter_id: u8) -> Result<bool, DialogueError> {
    if (counter_id as usize) < MAX_COUNTERS {
        Ok(true)
    } else {
        Err(DialogueError::InvalidCounterId)
    }
}

/// Warrant contract validator: checks `node_count <= MAX_NODES` (`256`).
pub const fn validate_node_count(node_count: usize) -> Result<bool, DialogueError> {
    if node_count <= MAX_NODES {
        Ok(true)
    } else {
        Err(DialogueError::NodeCapacityExceeded)
    }
}

/// Warrant contract validator: checks `choice_count <= MAX_CHOICES_PER_NODE` (`6`).
pub const fn validate_choice_count(choice_count: usize) -> Result<bool, DialogueError> {
    if choice_count <= MAX_CHOICES_PER_NODE {
        Ok(true)
    } else {
        Err(DialogueError::ChoiceCapacityExceeded)
    }
}

/// Warrant contract validator: checks `effect_count <= MAX_EFFECTS_PER_STEP` (`4`).
pub const fn validate_effect_count(effect_count: usize) -> Result<bool, DialogueError> {
    if effect_count <= MAX_EFFECTS_PER_STEP {
        Ok(true)
    } else {
        Err(DialogueError::EffectCapacityExceeded)
    }
}

/// Warrant contract validator: checks `len <= MAX_TEXT_LEN` (`128`).
pub const fn validate_text_len(len: usize) -> Result<bool, DialogueError> {
    if len <= MAX_TEXT_LEN {
        Ok(true)
    } else {
        Err(DialogueError::TextTooLong)
    }
}

/// Warrant contract validator: checks `version == WIRE_VERSION` (`1`).
pub const fn validate_wire_version(version: u16) -> Result<bool, DialogueError> {
    if version == WIRE_VERSION {
        Ok(true)
    } else {
        Err(DialogueError::UnsupportedVersion)
    }
}

/// Warrant contract validator: checks `hops <= MAX_AUTO_HOPS` (`16`).
pub const fn validate_auto_hops(hops: usize) -> Result<bool, DialogueError> {
    if hops <= MAX_AUTO_HOPS {
        Ok(true)
    } else {
        Err(DialogueError::AutoHopLimitExceeded)
    }
}

/// Inline, fixed-capacity printable ASCII text (`0x20..=0x7E`, up to `128` bytes).
///
/// Prevents log/control-character injection (`CWE-117`) and unbounded string
/// allocations (`CWE-400`) by storing text inline with zero heap allocation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FixedText {
    bytes: [u8; MAX_TEXT_LEN],
    len: u8,
}

impl FixedText {
    /// Creates an empty [`FixedText`].
    pub const fn empty() -> Self {
        Self {
            bytes: [0u8; MAX_TEXT_LEN],
            len: 0,
        }
    }

    /// Validates and constructs a [`FixedText`] from a byte slice.
    ///
    /// Rejects slices longer than [`MAX_TEXT_LEN`] or containing any byte
    /// outside printable ASCII `0x20..=0x7E`.
    pub fn from_bytes(input: &[u8]) -> Result<Self, DialogueError> {
        let _ = validate_text_len(input.len())?;
        let mut out = Self::empty();
        for (idx, &b) in input.iter().enumerate() {
            if !(0x20..=0x7E).contains(&b) {
                return Err(DialogueError::InvalidTextByte);
            }
            out.bytes[idx] = b;
        }
        out.len = input.len() as u8;
        Ok(out)
    }

    /// Validates and constructs a [`FixedText`] from a `&str`.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(input: &str) -> Result<Self, DialogueError> {
        Self::from_bytes(input.as_bytes())
    }

    /// Lossily sanitizes arbitrary bytes into a valid [`FixedText`]:
    /// truncates to [`MAX_TEXT_LEN`] and replaces non-printable bytes with `b'?'`.
    pub fn sanitize_lossy(input: &[u8]) -> Self {
        let mut out = Self::empty();
        let capped = if input.len() > MAX_TEXT_LEN {
            MAX_TEXT_LEN
        } else {
            input.len()
        };
        for (dst, &b) in out.bytes[..capped].iter_mut().zip(&input[..capped]) {
            *dst = if (0x20..=0x7E).contains(&b) { b } else { b'?' };
        }
        out.len = capped as u8;
        out
    }

    /// Returns the valid byte slice.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }

    /// Returns the valid printable ASCII string slice.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// Returns the byte length (`0..=MAX_TEXT_LEN`).
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Returns `true` if `len() == 0`.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Default for FixedText {
    fn default() -> Self {
        Self::empty()
    }
}

impl fmt::Debug for FixedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FixedText({:?})", self.as_str())
    }
}

impl fmt::Display for FixedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Pure-integer condition predicate evaluated against [`QuestState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Condition {
    /// Always evaluates to `true`.
    #[default]
    Always,
    /// True when boolean flag `id` is set (`true`).
    FlagSet(u16),
    /// True when boolean flag `id` is clear (`false`).
    FlagClear(u16),
    /// True when `counter[id] == value`.
    CounterEq(u8, i32),
    /// True when `counter[id] >= value`.
    CounterGe(u8, i32),
    /// True when `counter[id] < value`.
    CounterLt(u8, i32),
}

impl Condition {
    /// Validates that any referenced flag or counter ID is within bounds.
    pub const fn validate(self) -> Result<(), DialogueError> {
        match self {
            Self::Always => Ok(()),
            Self::FlagSet(id) | Self::FlagClear(id) => {
                if (id as usize) < MAX_FLAGS {
                    Ok(())
                } else {
                    Err(DialogueError::InvalidFlagId)
                }
            }
            Self::CounterEq(id, _) | Self::CounterGe(id, _) | Self::CounterLt(id, _) => {
                if (id as usize) < MAX_COUNTERS {
                    Ok(())
                } else {
                    Err(DialogueError::InvalidCounterId)
                }
            }
        }
    }
}

/// Pure-integer side-effect action applied to [`QuestState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Sets boolean flag `id` to `true`.
    SetFlag(u16),
    /// Clears boolean flag `id` to `false`.
    ClearFlag(u16),
    /// Adds `delta` to `counter[id]` using saturating `i32` arithmetic (`CWE-190`).
    AddCounter(u8, i32),
    /// Sets `counter[id]` to `value`.
    SetCounter(u8, i32),
}

impl Default for Effect {
    fn default() -> Self {
        Self::SetFlag(0)
    }
}

impl Effect {
    /// Validates that any referenced flag or counter ID is within bounds.
    pub const fn validate(self) -> Result<(), DialogueError> {
        match self {
            Self::SetFlag(id) | Self::ClearFlag(id) => {
                if (id as usize) < MAX_FLAGS {
                    Ok(())
                } else {
                    Err(DialogueError::InvalidFlagId)
                }
            }
            Self::AddCounter(id, _) | Self::SetCounter(id, _) => {
                if (id as usize) < MAX_COUNTERS {
                    Ok(())
                } else {
                    Err(DialogueError::InvalidCounterId)
                }
            }
        }
    }
}

/// Bounded quest flag and counter store (`256` packed boolean flags + `64` `i32` counters).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestState {
    flags: [u64; 4],
    counters: [i32; MAX_COUNTERS],
}

impl Default for QuestState {
    fn default() -> Self {
        Self::new()
    }
}

impl QuestState {
    /// Creates a zeroed [`QuestState`] (all flags `false`, all counters `0`).
    pub const fn new() -> Self {
        Self {
            flags: [0u64; 4],
            counters: [0i32; MAX_COUNTERS],
        }
    }

    /// Reads boolean flag `id` (`0..MAX_FLAGS`).
    pub const fn flag(&self, id: u16) -> Result<bool, DialogueError> {
        if (id as usize) >= MAX_FLAGS {
            return Err(DialogueError::InvalidFlagId);
        }
        let word = (id as usize) >> 6;
        let bit = (id as usize) & 63;
        Ok(((self.flags[word] >> bit) & 1) != 0)
    }

    /// Sets boolean flag `id` (`0..MAX_FLAGS`) to `value`.
    pub fn set_flag(&mut self, id: u16, value: bool) -> Result<(), DialogueError> {
        let _ = validate_flag_id(id)?;
        let word = (id as usize) >> 6;
        let bit = (id as usize) & 63;
        if value {
            self.flags[word] |= 1u64 << bit;
        } else {
            self.flags[word] &= !(1u64 << bit);
        }
        Ok(())
    }

    /// Reads `i32` counter `id` (`0..MAX_COUNTERS`).
    pub const fn counter(&self, id: u8) -> Result<i32, DialogueError> {
        if (id as usize) >= MAX_COUNTERS {
            return Err(DialogueError::InvalidCounterId);
        }
        Ok(self.counters[id as usize])
    }

    /// Sets `i32` counter `id` (`0..MAX_COUNTERS`) to `value`.
    pub fn set_counter(&mut self, id: u8, value: i32) -> Result<(), DialogueError> {
        let _ = validate_counter_id(id)?;
        self.counters[id as usize] = value;
        Ok(())
    }

    /// Adds `delta` to `counter[id]` using `saturating_add` (`CWE-190`) and returns the new value.
    pub fn add_counter(&mut self, id: u8, delta: i32) -> Result<i32, DialogueError> {
        let _ = validate_counter_id(id)?;
        let updated = self.counters[id as usize].saturating_add(delta);
        self.counters[id as usize] = updated;
        Ok(updated)
    }

    /// Evaluates a [`Condition`] against this [`QuestState`].
    pub const fn eval(&self, cond: Condition) -> Result<bool, DialogueError> {
        match cond {
            Condition::Always => Ok(true),
            Condition::FlagSet(id) => self.flag(id),
            Condition::FlagClear(id) => match self.flag(id) {
                Ok(v) => Ok(!v),
                Err(e) => Err(e),
            },
            Condition::CounterEq(id, target) => match self.counter(id) {
                Ok(v) => Ok(v == target),
                Err(e) => Err(e),
            },
            Condition::CounterGe(id, target) => match self.counter(id) {
                Ok(v) => Ok(v >= target),
                Err(e) => Err(e),
            },
            Condition::CounterLt(id, target) => match self.counter(id) {
                Ok(v) => Ok(v < target),
                Err(e) => Err(e),
            },
        }
    }

    /// Applies a single [`Effect`] to this [`QuestState`].
    pub fn apply(&mut self, effect: Effect) -> Result<(), DialogueError> {
        match effect {
            Effect::SetFlag(id) => self.set_flag(id, true),
            Effect::ClearFlag(id) => self.set_flag(id, false),
            Effect::AddCounter(id, delta) => self.add_counter(id, delta).map(|_| ()),
            Effect::SetCounter(id, val) => self.set_counter(id, val),
        }
    }

    /// Atomically validates and applies all `effects` to this [`QuestState`].
    ///
    /// If any effect has an out-of-range flag/counter ID, `self` is left untouched.
    pub fn apply_all(&mut self, effects: &[Effect]) -> Result<(), DialogueError> {
        for &eff in effects {
            eff.validate()?;
        }
        for &eff in effects {
            self.apply(eff)?;
        }
        Ok(())
    }

    /// Computes a deterministic 32-byte SHA-256 digest of all flags and counters.
    ///
    /// Performs **0 B** heap allocation.
    pub fn state_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(b"GDQ1-QUEST-STATE");
        for &word in &self.flags {
            hasher.update(&word.to_le_bytes());
        }
        for &counter in &self.counters {
            hasher.update(&counter.to_le_bytes());
        }
        hasher.digest()
    }
}

/// A single branching dialogue choice with a condition, target node, and up to `4` effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// Choice label displayed to the player.
    pub label: FixedText,
    /// Predicate that must evaluate to `true` for this choice to be available.
    pub condition: Condition,
    /// Optional target node ID (`None` ends the conversation).
    pub next_node: Option<u16>,
    /// Inline side-effect actions applied atomically when this choice is taken.
    pub effects: [Effect; MAX_EFFECTS_PER_STEP],
    /// Number of active entries in `effects` (`0..=MAX_EFFECTS_PER_STEP`).
    pub effect_count: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            label: FixedText::empty(),
            condition: Condition::Always,
            next_node: None,
            effects: [Effect::SetFlag(0); MAX_EFFECTS_PER_STEP],
            effect_count: 0,
        }
    }
}

impl Choice {
    /// Creates a new [`Choice`] with [`Condition::Always`] and zero effects.
    pub const fn new(label: FixedText, next_node: Option<u16>) -> Self {
        Self {
            label,
            condition: Condition::Always,
            next_node,
            effects: [Effect::SetFlag(0); MAX_EFFECTS_PER_STEP],
            effect_count: 0,
        }
    }

    /// Attaches a [`Condition`] to this choice.
    pub const fn with_condition(mut self, condition: Condition) -> Self {
        self.condition = condition;
        self
    }

    /// Appends an [`Effect`] to this choice (up to [`MAX_EFFECTS_PER_STEP`]).
    pub fn with_effect(mut self, effect: Effect) -> Result<Self, DialogueError> {
        effect.validate()?;
        let idx = self.effect_count as usize;
        if idx >= MAX_EFFECTS_PER_STEP {
            return Err(DialogueError::EffectCapacityExceeded);
        }
        self.effects[idx] = effect;
        self.effect_count += 1;
        Ok(self)
    }

    /// Returns the active effects slice.
    pub fn active_effects(&self) -> &[Effect] {
        &self.effects[..self.effect_count as usize]
    }
}

/// A single node in a [`DialogueGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogueNode {
    /// Speaker name.
    pub speaker: FixedText,
    /// Spoken line text.
    pub line: FixedText,
    /// Inline array of up to [`MAX_CHOICES_PER_NODE`] choices.
    pub choices: [Choice; MAX_CHOICES_PER_NODE],
    /// Number of active entries in `choices` (`0..=MAX_CHOICES_PER_NODE`).
    pub choice_count: u8,
    /// Optional automatic transition node when `choice_count == 0`.
    pub auto_next: Option<u16>,
}

impl Default for DialogueNode {
    fn default() -> Self {
        Self {
            speaker: FixedText::empty(),
            line: FixedText::empty(),
            choices: [Choice::default(); MAX_CHOICES_PER_NODE],
            choice_count: 0,
            auto_next: None,
        }
    }
}

impl DialogueNode {
    /// Creates a new [`DialogueNode`] with zero choices and `auto_next: None`.
    pub fn new(speaker: FixedText, line: FixedText) -> Self {
        Self {
            speaker,
            line,
            choices: [Choice::default(); MAX_CHOICES_PER_NODE],
            choice_count: 0,
            auto_next: None,
        }
    }

    /// Appends a [`Choice`] to this node (up to [`MAX_CHOICES_PER_NODE`]).
    ///
    /// Rejects adding a choice if `auto_next` is already `Some(_)`.
    pub fn with_choice(mut self, choice: Choice) -> Result<Self, DialogueError> {
        if self.auto_next.is_some() {
            return Err(DialogueError::AutoNextWithChoices);
        }
        let idx = self.choice_count as usize;
        if idx >= MAX_CHOICES_PER_NODE {
            return Err(DialogueError::ChoiceCapacityExceeded);
        }
        self.choices[idx] = choice;
        self.choice_count += 1;
        Ok(self)
    }

    /// Sets `auto_next` on this node (only valid when `choice_count == 0`).
    pub const fn with_auto_next(mut self, next: Option<u16>) -> Result<Self, DialogueError> {
        if next.is_some() && self.choice_count > 0 {
            return Err(DialogueError::AutoNextWithChoices);
        }
        self.auto_next = next;
        Ok(self)
    }

    /// Returns the active choices slice.
    pub fn active_choices(&self) -> &[Choice] {
        &self.choices[..self.choice_count as usize]
    }
}

/// Bounded branching dialogue graph holding up to [`MAX_NODES`] (`256`) nodes.
///
/// Pre-allocates its backing buffer once at construction so all subsequent
/// operations (`add_node`, `clear`, `start`, `available_choices`, `choose`,
/// `encode`, `decode`) perform **0 B** heap allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueGraph {
    nodes: Vec<DialogueNode>,
    max_nodes: usize,
}

impl DialogueGraph {
    /// Constructs a [`DialogueGraph`] with capacity for [`MAX_NODES`] (`256`) nodes.
    pub fn new() -> Self {
        Self {
            nodes: Vec::with_capacity(MAX_NODES),
            max_nodes: MAX_NODES,
        }
    }

    /// Constructs a [`DialogueGraph`] with a caller-specified capacity `1..=MAX_NODES`.
    pub fn with_capacity(max_nodes: usize) -> Result<Self, DialogueError> {
        if max_nodes == 0 || max_nodes > MAX_NODES {
            return Err(DialogueError::NodeCapacityExceeded);
        }
        Ok(Self {
            nodes: Vec::with_capacity(max_nodes),
            max_nodes,
        })
    }

    /// Clears all nodes while retaining the pre-allocated capacity (**0 B** allocation).
    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    /// Returns the number of nodes currently in the graph.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the pre-allocated node capacity.
    pub const fn capacity(&self) -> usize {
        self.max_nodes
    }

    /// Appends a [`DialogueNode`] and returns its assigned `u16` node ID.
    pub fn add_node(&mut self, node: DialogueNode) -> Result<u16, DialogueError> {
        if self.nodes.len() >= self.max_nodes {
            return Err(DialogueError::NodeCapacityExceeded);
        }
        validate_node_structure(&node, None)?;
        let id = self.nodes.len() as u16;
        self.nodes.push(node);
        Ok(id)
    }

    /// Returns a reference to node `id`, or `Err(DialogueError::InvalidNodeId)`.
    pub fn node(&self, id: u16) -> Result<&DialogueNode, DialogueError> {
        self.nodes
            .get(id as usize)
            .ok_or(DialogueError::InvalidNodeId)
    }

    /// Validates all nodes, targets, conditions, and effects in the graph.
    pub fn validate(&self) -> Result<(), DialogueError> {
        let _ = validate_node_count(self.nodes.len())?;
        for node in &self.nodes {
            validate_node_structure(node, Some(self.nodes.len()))?;
        }
        Ok(())
    }
}

impl Default for DialogueGraph {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_node_structure(
    node: &DialogueNode,
    node_count: Option<usize>,
) -> Result<(), DialogueError> {
    let _ = validate_choice_count(node.choice_count as usize)?;
    if node.choice_count > 0 && node.auto_next.is_some() {
        return Err(DialogueError::AutoNextWithChoices);
    }
    if let Some(next_id) = node.auto_next {
        if let Some(count) = node_count {
            if (next_id as usize) >= count {
                return Err(DialogueError::InvalidNodeId);
            }
        } else if (next_id as usize) >= MAX_NODES {
            return Err(DialogueError::InvalidNodeId);
        }
    }
    for choice in node.active_choices() {
        let _ = validate_effect_count(choice.effect_count as usize)?;
        choice.condition.validate()?;
        if let Some(next_id) = choice.next_node {
            if let Some(count) = node_count {
                if (next_id as usize) >= count {
                    return Err(DialogueError::InvalidNodeId);
                }
            } else if (next_id as usize) >= MAX_NODES {
                return Err(DialogueError::InvalidNodeId);
            }
        }
        for &eff in choice.active_effects() {
            eff.validate()?;
        }
    }
    Ok(())
}

/// Inline, zero-allocation list of available choice indices for the active node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AvailableChoices {
    indices: [u8; MAX_CHOICES_PER_NODE],
    len: u8,
}

impl AvailableChoices {
    /// Returns the slice of available raw choice indices (`0..node.choice_count`).
    pub fn as_slice(&self) -> &[u8] {
        &self.indices[..self.len as usize]
    }

    /// Returns the number of available choices.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Returns `true` if no choices are available.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Deterministic branching dialogue VM runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DialogueRunner {
    active_node: Option<u16>,
}

impl DialogueRunner {
    /// Creates a new idle [`DialogueRunner`] (`active_node == None`).
    pub const fn new() -> Self {
        Self { active_node: None }
    }

    /// Returns the currently active node ID, if any.
    pub const fn active_node(&self) -> Option<u16> {
        self.active_node
    }

    /// Starts a dialogue at `entry_node`, following any `auto_next` chain up to [`MAX_AUTO_HOPS`].
    ///
    /// Performs **0 B** heap allocation and leaves `self.active_node` unchanged on error.
    pub fn start(
        &mut self,
        graph: &DialogueGraph,
        entry_node: u16,
        _quest: &QuestState,
    ) -> Result<Option<u16>, DialogueError> {
        let resolved = resolve_auto_chain(graph, Some(entry_node))?;
        self.active_node = resolved;
        Ok(resolved)
    }

    /// Filters the active node's choices by evaluating each [`Choice::condition`] against `quest`.
    ///
    /// Performs **0 B** heap allocation.
    pub fn available_choices(
        &self,
        graph: &DialogueGraph,
        quest: &QuestState,
    ) -> Result<AvailableChoices, DialogueError> {
        let node_id = self.active_node.ok_or(DialogueError::NoActiveNode)?;
        let node = graph.node(node_id)?;
        let mut out = AvailableChoices::default();
        for (idx, choice) in node.active_choices().iter().enumerate() {
            if quest.eval(choice.condition)? {
                out.indices[out.len as usize] = idx as u8;
                out.len += 1;
            }
        }
        Ok(out)
    }

    /// Executes `choice_idx` on the active node:
    /// 1. Verifies `choice_idx` is in bounds and its [`Condition`] holds.
    /// 2. Validates all [`Effect`]s and resolves `next_node` + `auto_next` chain (`<= MAX_AUTO_HOPS`).
    /// 3. Atomically applies effects to `quest` and updates `self.active_node`.
    ///
    /// Performs **0 B** heap allocation and leaves `quest` and `self` untouched on any error.
    pub fn choose(
        &mut self,
        choice_idx: usize,
        graph: &DialogueGraph,
        quest: &mut QuestState,
    ) -> Result<Option<u16>, DialogueError> {
        let node_id = self.active_node.ok_or(DialogueError::NoActiveNode)?;
        let node = graph.node(node_id)?;
        let choice = node
            .active_choices()
            .get(choice_idx)
            .ok_or(DialogueError::InvalidChoiceIndex)?;

        if !quest.eval(choice.condition)? {
            return Err(DialogueError::ConditionNotMet);
        }

        let effects = choice.active_effects();
        for &eff in effects {
            eff.validate()?;
        }

        let resolved_next = resolve_auto_chain(graph, choice.next_node)?;

        // Commit phase (infallible after validation above).
        quest.apply_all(effects)?;
        self.active_node = resolved_next;
        Ok(resolved_next)
    }
}

fn resolve_auto_chain(
    graph: &DialogueGraph,
    start: Option<u16>,
) -> Result<Option<u16>, DialogueError> {
    let Some(mut cur) = start else {
        return Ok(None);
    };
    let mut hops = 0usize;
    loop {
        let node = graph.node(cur)?;
        if node.choice_count == 0 {
            if let Some(next_id) = node.auto_next {
                hops += 1;
                let _ = validate_auto_hops(hops)?;
                cur = next_id;
                continue;
            }
        }
        return Ok(Some(cur));
    }
}

// ---------------------------------------------------------------------------
// Canonical GDQ1 Little-Endian Binary Wire Codec
// ---------------------------------------------------------------------------

fn condition_wire_len(cond: Condition) -> usize {
    match cond {
        Condition::Always => 1,
        Condition::FlagSet(_) | Condition::FlagClear(_) => 3,
        Condition::CounterEq(_, _) | Condition::CounterGe(_, _) | Condition::CounterLt(_, _) => 6,
    }
}

fn effect_wire_len(eff: Effect) -> usize {
    match eff {
        Effect::SetFlag(_) | Effect::ClearFlag(_) => 3,
        Effect::AddCounter(_, _) | Effect::SetCounter(_, _) => 6,
    }
}

/// Computes the exact `GDQ1` encoded byte length for `graph` + `QuestState`.
pub fn wire_len(graph: &DialogueGraph) -> usize {
    let mut total = WIRE_HEADER_BYTES + WIRE_QUEST_BYTES + WIRE_TRAILER_BYTES;
    for node in &graph.nodes {
        total += 1 + node.speaker.len();
        total += 1 + node.line.len();
        total += 1; // choice_count
        total += if node.auto_next.is_some() { 3 } else { 1 };
        for choice in node.active_choices() {
            total += 1 + choice.label.len();
            total += condition_wire_len(choice.condition);
            total += if choice.next_node.is_some() { 3 } else { 1 };
            total += 1; // effect_count
            for &eff in choice.active_effects() {
                total += effect_wire_len(eff);
            }
        }
    }
    total
}

struct WireWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> WireWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn write_u8(&mut self, v: u8) -> Result<(), DialogueError> {
        if self.pos >= self.buf.len() {
            return Err(DialogueError::BufferTooSmall);
        }
        self.buf[self.pos] = v;
        self.pos += 1;
        Ok(())
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), DialogueError> {
        let end = self
            .pos
            .checked_add(bytes.len())
            .ok_or(DialogueError::BufferTooSmall)?;
        if end > self.buf.len() {
            return Err(DialogueError::BufferTooSmall);
        }
        self.buf[self.pos..end].copy_from_slice(bytes);
        self.pos = end;
        Ok(())
    }

    fn write_u16_le(&mut self, v: u16) -> Result<(), DialogueError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i32_le(&mut self, v: i32) -> Result<(), DialogueError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u64_le(&mut self, v: u64) -> Result<(), DialogueError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_text(&mut self, text: &FixedText) -> Result<(), DialogueError> {
        self.write_u8(text.len() as u8)?;
        self.write_bytes(text.as_bytes())
    }

    fn write_opt_node(&mut self, opt: Option<u16>) -> Result<(), DialogueError> {
        match opt {
            None => self.write_u8(0),
            Some(id) => {
                self.write_u8(1)?;
                self.write_u16_le(id)
            }
        }
    }

    fn write_condition(&mut self, cond: Condition) -> Result<(), DialogueError> {
        match cond {
            Condition::Always => self.write_u8(0),
            Condition::FlagSet(id) => {
                self.write_u8(1)?;
                self.write_u16_le(id)
            }
            Condition::FlagClear(id) => {
                self.write_u8(2)?;
                self.write_u16_le(id)
            }
            Condition::CounterEq(id, val) => {
                self.write_u8(3)?;
                self.write_u8(id)?;
                self.write_i32_le(val)
            }
            Condition::CounterGe(id, val) => {
                self.write_u8(4)?;
                self.write_u8(id)?;
                self.write_i32_le(val)
            }
            Condition::CounterLt(id, val) => {
                self.write_u8(5)?;
                self.write_u8(id)?;
                self.write_i32_le(val)
            }
        }
    }

    fn write_effect(&mut self, eff: Effect) -> Result<(), DialogueError> {
        match eff {
            Effect::SetFlag(id) => {
                self.write_u8(0)?;
                self.write_u16_le(id)
            }
            Effect::ClearFlag(id) => {
                self.write_u8(1)?;
                self.write_u16_le(id)
            }
            Effect::AddCounter(id, delta) => {
                self.write_u8(2)?;
                self.write_u8(id)?;
                self.write_i32_le(delta)
            }
            Effect::SetCounter(id, val) => {
                self.write_u8(3)?;
                self.write_u8(id)?;
                self.write_i32_le(val)
            }
        }
    }
}

/// Encodes `graph` and `quest` into `out` in canonical `GDQ1` format with trailing SHA-256.
///
/// Performs **0 B** heap allocation.
pub fn encode(
    graph: &DialogueGraph,
    quest: &QuestState,
    out: &mut [u8],
) -> Result<usize, DialogueError> {
    graph.validate()?;
    let needed = wire_len(graph);
    if out.len() < needed {
        return Err(DialogueError::BufferTooSmall);
    }

    let mut w = WireWriter::new(out);
    w.write_bytes(&WIRE_MAGIC)?;
    w.write_u16_le(WIRE_VERSION)?;
    w.write_u16_le(0)?; // reserved_flags
    w.write_u16_le(graph.node_count() as u16)?;
    w.write_u16_le(0)?; // reserved

    for &word in &quest.flags {
        w.write_u64_le(word)?;
    }
    for &counter in &quest.counters {
        w.write_i32_le(counter)?;
    }

    for node in &graph.nodes {
        w.write_text(&node.speaker)?;
        w.write_text(&node.line)?;
        w.write_u8(node.choice_count)?;
        w.write_opt_node(node.auto_next)?;
        for choice in node.active_choices() {
            w.write_text(&choice.label)?;
            w.write_condition(choice.condition)?;
            w.write_opt_node(choice.next_node)?;
            w.write_u8(choice.effect_count)?;
            for &eff in choice.active_effects() {
                w.write_effect(eff)?;
            }
        }
    }

    let payload_end = w.pos;
    let digest = sha256(&w.buf[..payload_end]);
    w.write_bytes(&digest)?;
    Ok(w.pos)
}

struct WireReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_u8(&mut self) -> Result<u8, DialogueError> {
        if self.pos >= self.buf.len() {
            return Err(DialogueError::TruncatedWire);
        }
        let v = self.buf[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], DialogueError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(DialogueError::TruncatedWire)?;
        if end > self.buf.len() {
            return Err(DialogueError::TruncatedWire);
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u16_le(&mut self) -> Result<u16, DialogueError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_i32_le(&mut self) -> Result<i32, DialogueError> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64_le(&mut self) -> Result<u64, DialogueError> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_text(&mut self) -> Result<FixedText, DialogueError> {
        let len = self.read_u8()? as usize;
        let _ = validate_text_len(len)?;
        let bytes = self.read_bytes(len)?;
        FixedText::from_bytes(bytes)
    }

    fn read_opt_node(&mut self, node_count: usize) -> Result<Option<u16>, DialogueError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => {
                let id = self.read_u16_le()?;
                if (id as usize) >= node_count {
                    return Err(DialogueError::InvalidNodeId);
                }
                Ok(Some(id))
            }
            _ => Err(DialogueError::InvalidOptionalNodeTag),
        }
    }

    fn read_condition(&mut self) -> Result<Condition, DialogueError> {
        let tag = self.read_u8()?;
        let cond = match tag {
            0 => Condition::Always,
            1 => Condition::FlagSet(self.read_u16_le()?),
            2 => Condition::FlagClear(self.read_u16_le()?),
            3 => Condition::CounterEq(self.read_u8()?, self.read_i32_le()?),
            4 => Condition::CounterGe(self.read_u8()?, self.read_i32_le()?),
            5 => Condition::CounterLt(self.read_u8()?, self.read_i32_le()?),
            _ => return Err(DialogueError::InvalidConditionTag),
        };
        cond.validate()?;
        Ok(cond)
    }

    fn read_effect(&mut self) -> Result<Effect, DialogueError> {
        let tag = self.read_u8()?;
        let eff = match tag {
            0 => Effect::SetFlag(self.read_u16_le()?),
            1 => Effect::ClearFlag(self.read_u16_le()?),
            2 => Effect::AddCounter(self.read_u8()?, self.read_i32_le()?),
            3 => Effect::SetCounter(self.read_u8()?, self.read_i32_le()?),
            _ => return Err(DialogueError::InvalidEffectTag),
        };
        eff.validate()?;
        Ok(eff)
    }

    fn read_node(&mut self, node_count: usize) -> Result<DialogueNode, DialogueError> {
        let speaker = self.read_text()?;
        let line = self.read_text()?;
        let choice_count = self.read_u8()?;
        let _ = validate_choice_count(choice_count as usize)?;
        let auto_next = self.read_opt_node(node_count)?;
        if choice_count > 0 && auto_next.is_some() {
            return Err(DialogueError::AutoNextWithChoices);
        }

        let mut node = DialogueNode::new(speaker, line);
        node.auto_next = auto_next;
        node.choice_count = choice_count;
        for slot in &mut node.choices[..choice_count as usize] {
            let label = self.read_text()?;
            let condition = self.read_condition()?;
            let next_node = self.read_opt_node(node_count)?;
            let effect_count = self.read_u8()?;
            let _ = validate_effect_count(effect_count as usize)?;
            let mut choice = Choice::new(label, next_node).with_condition(condition);
            choice.effect_count = effect_count;
            for eff_slot in &mut choice.effects[..effect_count as usize] {
                *eff_slot = self.read_effect()?;
            }
            *slot = choice;
        }
        Ok(node)
    }
}

fn ct_eq_32(a: &[u8], b: &[u8; 32]) -> bool {
    if a.len() != 32 {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Decodes a canonical `GDQ1` wire payload into `dst_graph` and `dst_quest`.
///
/// Two-pass atomic decoding:
/// - Pass 1 validates length, `GDQ1` header, constant-time SHA-256 trailer,
///   all nodes/choices/effects/conditions, and exact payload end.
/// - Pass 2 writes into `dst_quest` and `dst_graph` with **0 B** heap allocation.
///   On any `Err`, both `dst_graph` and `dst_quest` are left completely untouched.
pub fn decode(
    wire: &[u8],
    dst_graph: &mut DialogueGraph,
    dst_quest: &mut QuestState,
) -> Result<(), DialogueError> {
    if wire.len() < MIN_WIRE_BYTES {
        return Err(DialogueError::TruncatedWire);
    }
    if wire.len() > MAX_WIRE_BYTES {
        return Err(DialogueError::InvalidWireLength);
    }

    let payload_end = wire.len() - WIRE_TRAILER_BYTES;
    let payload = &wire[..payload_end];
    let trailer = &wire[payload_end..];
    let expected_digest = sha256(payload);
    if !ct_eq_32(trailer, &expected_digest) {
        return Err(DialogueError::IntegrityCheckFailed);
    }

    let mut r = WireReader::new(payload);
    let magic = r.read_bytes(4)?;
    if magic != WIRE_MAGIC {
        return Err(DialogueError::InvalidMagic);
    }
    let version = r.read_u16_le()?;
    let _ = validate_wire_version(version)?;
    let reserved_flags = r.read_u16_le()?;
    if reserved_flags != 0 {
        return Err(DialogueError::InvalidWireHeader);
    }
    let node_count = r.read_u16_le()? as usize;
    let _ = validate_node_count(node_count)?;
    if node_count > dst_graph.capacity() {
        return Err(DialogueError::NodeCapacityExceeded);
    }
    let reserved = r.read_u16_le()?;
    if reserved != 0 {
        return Err(DialogueError::InvalidWireHeader);
    }

    let quest_start = r.pos;
    // Skip QuestState during Pass 1 validation (288 bytes).
    let _ = r.read_bytes(WIRE_QUEST_BYTES)?;

    let nodes_start = r.pos;
    for _ in 0..node_count {
        let _ = r.read_node(node_count)?;
    }
    if r.pos != payload_end {
        return Err(DialogueError::TrailingBytes);
    }

    // Pass 2: infallible commit (0 B heap allocation).
    let mut qr = WireReader::new(&payload[quest_start..nodes_start]);
    for word in &mut dst_quest.flags {
        *word = qr.read_u64_le().unwrap_or(0);
    }
    for counter in &mut dst_quest.counters {
        *counter = qr.read_i32_le().unwrap_or(0);
    }

    dst_graph.clear();
    let mut nr = WireReader::new(&payload[nodes_start..payload_end]);
    for _ in 0..node_count {
        if let Ok(node) = nr.read_node(node_count) {
            dst_graph.nodes.push(node);
        }
    }
    Ok(())
}
