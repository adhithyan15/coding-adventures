//! Extended lock-step state: RAM, status characters, ports, `DCL` bank and the
//! `SRC` latch (ING04 slice C2, issue #21557, finding F16).
//!
//! The PF46 section 10.1 tuple ([`TraceRow`](crate::TraceRow)) holds only the
//! CPU's registers.  A machine whose RAM decoder aliases two addresses, or whose
//! `WMP` writes the wrong output port, therefore agrees on every tuple until a
//! program happens to read the damage back into `ACC`.  [`ExtState`] is the rest
//! of the state, carried *beside* the tuple so that the tuple itself (and every
//! oracle, golden file and test written against it) is unchanged.
//!
//! ## Voting
//!
//! Every field is an `Option`.  `Some` means "this oracle models that state and
//! here it is"; `None` means **"does not vote"**: the oracle lacks the state, and
//! the runner never compares it, neither against another oracle nor against a
//! default.  A field is compared only between the oracles that vote on it, and
//! only when there are at least two of them.  [`Run::ext_compared`] counts those
//! comparisons, so a run in which a field was never compared is visible rather
//! than silently "agreeing".
//!
//! Visible is not the same as refused.  A [`Verdict::Agree`](crate::Verdict) is
//! still an `Ok` when every counter is 0 (an oracle wrapper that forgot to
//! forward `ext_state`, say).  So **a lock-step agreement says nothing about a
//! field unless [`Run::require_ext_compared`] passed for it**; name the fields
//! you rely on with an [`ExtFieldSet`].
//!
//! ```text
//!   field      oracle A     oracle B     netlist (no RAM)     outcome
//!   ram        Some(x)      Some(x)      None                 A = B: agree
//!   ram        Some(x)      Some(y)      None                 diverged (A, B)
//!   ram        Some(x)      None         None                 not compared
//! ```
//!
//! [`Run::ext_compared`]: crate::Run::ext_compared
//! [`Run::require_ext_compared`]: crate::Run::require_ext_compared
//!
//! ## The fields (ISA-ingot4x-step-model sections 4.1 and 9.1)
//!
//! | field | state | written by |
//! |---|---|---|
//! | `ram` | digest of the 4 x 4 x 16 main characters | `WRM` |
//! | `status` | digest of the 4 x 4 x 4 status characters | `WR0..WR3` |
//! | `outputs` | the four RAM output-port latches, one per bank | `WMP` |
//! | `rom_port` | the single ROM-port latch | `WRR` |
//! | `dcl` | the **2-bit** RAM bank | `DCL` |
//! | `src` | the latched register (2 bits) and character (4 bits) | `SRC` |
//!
//! Two things are deliberately **not** here, because no 4004 oracle models them
//! and so nothing could vote: `DCL`'s third bit `dcl[2]` (both oracles reduce
//! `DCL` to `ACC[1:0]`) and the chip-select bits `src[7:6]` (both drop them).
//!
//! ## Why a digest for the RAM arrays
//!
//! The arrays are 1,280 bits; a row is kept for every oracle in a ring buffer
//! and printed on divergence, so they are folded into 64 bits each
//! ([`nibble_digest`]).  Two arrays of equal length that differ in exactly one
//! character always have different digests.  Arrays differing in several
//! characters could collide in principle; this is a test harness over
//! non-adversarial oracles, and a differential fuzzer that wants certainty can
//! compare the full snapshots as well.

/// Number of extended fields.
pub const EXT_FIELD_COUNT: usize = 6;

/// Names of the extended fields, in [`ExtState::fields`] order.
pub const EXT_FIELD_NAMES: [&str; EXT_FIELD_COUNT] =
    ["ram", "status", "outputs", "rom_port", "dcl", "src"];

/// A set of extended fields: what a caller requires to have been compared
/// ([`Run::require_ext_compared`](crate::Run::require_ext_compared)) and what an
/// oracle claims to vote on ([`Oracle::ext_claims`](crate::Oracle::ext_claims)).
///
/// ```
/// use cpu_lockstep::ExtFieldSet;
/// let ports = ExtFieldSet::OUTPUTS | ExtFieldSet::ROM_PORT;
/// assert_eq!(ports.names(), ["outputs", "rom_port"]);
/// assert_eq!(ports & ExtFieldSet::RAM, ExtFieldSet::EMPTY);
/// assert_eq!(ExtFieldSet::ALL.names().len(), cpu_lockstep::EXT_FIELD_COUNT);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtFieldSet(u8);

impl ExtFieldSet {
    /// No field.
    pub const EMPTY: Self = Self(0);
    /// Main RAM characters.
    pub const RAM: Self = Self(1 << 0);
    /// Status characters.
    pub const STATUS: Self = Self(1 << 1);
    /// RAM output ports.
    pub const OUTPUTS: Self = Self(1 << 2);
    /// ROM port.
    pub const ROM_PORT: Self = Self(1 << 3);
    /// 2-bit RAM bank.
    pub const DCL: Self = Self(1 << 4);
    /// `SRC` latch.
    pub const SRC: Self = Self(1 << 5);
    /// All six fields.
    pub const ALL: Self = Self((1 << EXT_FIELD_COUNT) - 1);

    /// True if no field is in the set.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True if the field at `index` of [`EXT_FIELD_NAMES`] is in the set.
    pub fn contains_index(self, index: usize) -> bool {
        index < EXT_FIELD_COUNT && self.0 & (1 << index) != 0
    }

    /// The names of the fields in the set, in [`EXT_FIELD_NAMES`] order.
    pub fn names(self) -> Vec<&'static str> {
        (0..EXT_FIELD_COUNT)
            .filter(|&i| self.contains_index(i))
            .map(|i| EXT_FIELD_NAMES[i])
            .collect()
    }
}

impl std::ops::BitOr for ExtFieldSet {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitAnd for ExtFieldSet {
    type Output = Self;
    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

/// What a [`FieldDiff`](crate::FieldDiff) shows for an oracle that lacks a field.
pub const DOES_NOT_VOTE: &str = "does not vote";

/// The latched `SRC` address.  Values are not masked, so a wrong one is visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SrcLatch {
    /// RAM register within the chip (architecturally 0..4).
    pub register: u8,
    /// Character within the register (architecturally 0..16).
    pub character: u8,
}

/// The state outside the PF46 tuple.  `None` means "does not vote".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtState {
    /// [`nibble_digest`] of the main characters, in (bank, register, character) order.
    pub ram: Option<u64>,
    /// [`nibble_digest`] of the status characters, in (bank, register, index) order.
    pub status: Option<u64>,
    /// RAM output-port latches, indexed by bank.
    pub outputs: Option<[u8; 4]>,
    /// ROM-port latch.
    pub rom_port: Option<u8>,
    /// Selected RAM bank: the 2-bit `dcl[1:0]`, not the 3-bit `DCL` latch.
    pub dcl: Option<u8>,
    /// The `SRC` address latch.
    pub src: Option<SrcLatch>,
}

impl ExtState {
    /// An oracle that models none of this state: it votes on nothing.
    pub const NONE: ExtState = ExtState {
        ram: None,
        status: None,
        outputs: None,
        rom_port: None,
        dcl: None,
        src: None,
    };

    /// The fields rendered for comparison and reports, in [`EXT_FIELD_NAMES`]
    /// order; `None` where this oracle does not vote.
    pub fn fields(&self) -> [Option<String>; EXT_FIELD_COUNT] {
        [
            self.ram.map(|d| format!("{d:016x}")),
            self.status.map(|d| format!("{d:016x}")),
            self.outputs.map(|o| format!("{o:?}")),
            self.rom_port.map(|v| v.to_string()),
            self.dcl.map(|v| v.to_string()),
            self.src
                .map(|s| format!("reg {} char {}", s.register, s.character)),
        ]
    }
}

/// FNV-1a (64-bit) over a RAM array, one byte per character, in the caller's
/// order.  Bytes are not masked: a character holding `0x1F` differs from `0x0F`.
///
/// Each step is `h <- (h XOR byte) * prime` with an odd prime, which is a
/// bijection on `h`; hence two equal-length inputs that differ in one byte
/// always end in different digests.
///
/// ```
/// use cpu_lockstep::ext::nibble_digest;
/// assert_ne!(nibble_digest([0, 1, 0]), nibble_digest([1, 0, 0]));
/// assert_eq!(nibble_digest([]), 0xcbf2_9ce4_8422_2325);
/// ```
pub fn nibble_digest(characters: impl IntoIterator<Item = u8>) -> u64 {
    characters
        .into_iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}
