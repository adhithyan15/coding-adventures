//! The vocabulary of the public API. Moved from `durable-queue` (DQ02
//! revision 1), keyed by (message, attempt) instead of a queue item.

use alloc::vec::Vec;

use idempotency_store::{Fingerprint, Key, Outcome};
use mono_clock::Ticks;
use record_log::{LogError, Recovery};

/// What a doubt blocks: 1 to 32 opaque bytes. A consumer usually passes the
/// place a delivery came from.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Scope(Vec<u8>);

impl Scope {
    /// Longest name accepted.
    pub const MAX: usize = 32;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty() && bytes.len() <= Self::MAX).then(|| Scope(bytes.to_vec()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Seconds from a source that survives restarts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct WallSecs(pub u64);

/// Where the latest attempt of a message is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum EntryState {
    /// The effect may be happening or have happened.
    Began,
    /// Handed over completely; the result is not yet known to be good.
    Awaiting,
    /// Nobody knows whether the effect happened.
    InDoubt,
    /// It did not happen (or a decision says try again): a new attempt may
    /// begin.
    Rearmed,
    /// Confirmed done (terminal).
    Done,
    /// Given up (terminal).
    Dead,
}

impl EntryState {
    /// No transition leads out of a terminal state.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Dead)
    }
}

/// Who says the work was done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConfirmKind {
    /// The executing device or service reported completion.
    Device,
    /// A human confirmed it.
    Person,
    /// An independent check, for example a scan of the result.
    Observation,
    /// The consumer's explicit policy accepted it without evidence.
    Assumed,
}

/// Evidence that an effect is done. The ledger never makes one itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Confirmation {
    /// Who says so.
    pub kind: ConfirmKind,
    /// What they say.
    pub evidence: Outcome,
}

/// Whether a doubt stops its scope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnInDoubt {
    /// Nothing begins in the scope until the doubt is resolved.
    Block,
    /// Other messages begin past it.
    Continue,
}

/// Who decided that an effect should be tried again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// A person.
    Person,
    /// The consumer's policy, where the backend makes a resend harmless.
    Policy,
}

/// The two clocks: monotonic for how long a backend has to answer, wall for
/// everything that must mean the same thing after a restart.
pub trait TimeSource {
    /// Monotonic time.
    fn mono(&mut self) -> Ticks;
    /// Seconds from a source that survives restarts, if there is one.
    fn wall(&mut self) -> Option<WallSecs>;
}

/// Where the ledger gets the number that tells one run from every other: a
/// random one. It must not repeat across restarts, so the operating system's
/// random source, not a counter or a seeded generator. The ledger never reads
/// one itself; the consumer injects it.
pub trait NonceSource {
    /// A fresh value, or `None` if there is none to be had.
    fn nonce(&mut self) -> Option<u64>;
}

/// Limits of a ledger.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LedgerConfig {
    /// Most messages not yet terminal.
    pub max_entries: u32,
    /// Longest `meta`.
    pub max_meta: u16,
    /// Longest checkpoint.
    pub max_checkpoint: u16,
    /// Attempts begun before a retryable failure becomes `Dead`.
    pub max_attempts: u8,
    /// Most messages (live and ended together), and most event keys,
    /// remembered at once. A full table answers `Full`; nothing is evicted.
    pub max_keys: u32,
    /// An ended message is forgotten when the wall clock says this many
    /// seconds have passed since the later of its end and its publication (an
    /// event key: since its decision), never by count. Must exceed
    /// `max_message_age_secs`.
    pub retention_secs: u64,
    /// The longest time after publication at which the queue may still deliver
    /// a message (redelivery, expiry and dead-letter replay included).
    pub max_message_age_secs: u64,
    /// Terminal entries still visible to `get`.
    pub history: u16,
}

/// What is recorded before an effect.
#[derive(Clone, Debug)]
pub struct Begin<'a> {
    /// The message being acted on.
    pub message: Key,
    /// The caller's digest of its payload.
    pub fingerprint: Fingerprint,
    /// What a doubt about it blocks.
    pub scope: Scope,
    /// Whether it does.
    pub on_in_doubt: OnInDoubt,
    /// The revision of the policy this attempt is committed under.
    pub policy_rev: u64,
    /// When the message was **first** published, in wall seconds: the same on
    /// every delivery of it. Required once the ledger has a wall clock.
    pub published: Option<WallSecs>,
    /// Seconds (monotonic) the backend has to answer; `None` for ever.
    pub within_secs: Option<u32>,
    /// Seconds after hand-off by which confirmation is expected.
    pub confirm_within: Option<u32>,
    /// Small caller data kept in memory.
    pub meta: &'a [u8],
}

/// The answer to `delivered`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivered {
    /// Nothing is in the way: `begin` may be called, for this attempt.
    Begin {
        /// The number the attempt will have.
        attempt: u8,
    },
    /// The effect may have happened; only a decision moves it on.
    InDoubt,
    /// Handed over; waiting for a confirmation.
    Awaiting,
    /// Already over: acknowledge the delivery and drop it.
    Ended(EntryState),
    /// Records may have been lost, so an attempt cannot be told from a new
    /// one. Nothing begins until a person clears the hold.
    Held,
}

/// The answer to `begin`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Begun {
    /// Durable: the effect may now start.
    Token(Token),
    /// A doubt blocks the scope.
    Blocked {
        /// The message to resolve.
        by: Key,
    },
    /// The message's state does not allow an attempt.
    NotBeginnable(EntryState),
    /// The message is in use with another fingerprint.
    Conflict,
    /// Records may have been lost; see [`crate::Ledger::held`].
    Held,
    /// A message the ledger does not hold that may have been done and
    /// forgotten (published at or before the forgotten mark), or whose age is
    /// over the limit or cannot be established. A person decides.
    TooOld,
}

/// The right to report on one attempt.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Token {
    /// The message.
    pub message: Key,
    /// The log sequence number of the opening record of the run that gave it
    /// out. Not unique by itself: rot in a segment's header can hide the
    /// segment from a salvage, which then issues its numbers again.
    pub epoch: u64,
    /// That run's number from the [`NonceSource`].
    pub nonce: u64,
    /// Which attempt.
    pub attempt: u8,
}

/// How an effect ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Ended {
    /// Done, and here is who says so.
    Confirmed(Confirmation),
    /// Handed over; nothing proves it was done.
    Sent(Outcome),
    /// It did not happen.
    Failed {
        /// Try again, while attempts remain.
        retry: bool,
        /// Why.
        reason: Outcome,
    },
    /// The backend never started it.
    NotStarted(Outcome),
    /// Nobody knows.
    Unknown(Outcome),
}

/// A decision about an entry that is awaiting confirmation or in doubt.
/// A re-armed entry takes `Confirm` and `Abandon` too.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Resolve {
    /// It was done.
    Confirm(Confirmation),
    /// Do it again. **The only way out of doubt to a new attempt.**
    Retry(Source),
    /// Give up.
    Abandon(Outcome),
}

/// Names one confirmation event, so that a repeat applies once.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EventKey {
    /// The event.
    pub key: Key,
    /// The caller's digest of it.
    pub fingerprint: Fingerprint,
}

/// The answer to `resolve`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolved {
    /// Done now; the state it led to.
    Applied(EntryState),
    /// This event was applied before; the state it led to then.
    AlreadyApplied(EntryState),
    /// The event key is in use for a different event.
    Conflict,
}

/// An entry as seen from outside. Terminal entries keep only the summary
/// fields.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EntryView {
    /// The message.
    pub message: Key,
    /// What a doubt about it blocks.
    pub scope: Scope,
    /// Its state.
    pub state: EntryState,
    /// Attempts begun.
    pub attempt: u8,
    /// The policy revision of the latest attempt.
    pub policy_rev: u64,
    /// Who last decided to try again, if anybody.
    pub retried_by: Option<Source>,
    /// When confirmation is expected.
    pub confirm_by: Option<WallSecs>,
    /// Who confirmed it, once done.
    pub confirmation: Option<ConfirmKind>,
    /// The last outcome or reason given.
    pub reason: Outcome,
    /// The caller's small data.
    pub meta: Vec<u8>,
    /// The last checkpoint.
    pub checkpoint: Vec<u8>,
}

/// Something `maintain` noticed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    /// The backend did not answer in time; the entry is `InDoubt`.
    WithinPassed(Key),
    /// Confirmation is overdue (nothing changed).
    ConfirmationOverdue(Key),
}

/// Why nothing may begin. In order of severity.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum HoldReason {
    /// An interrupted or rotted last write: at most one record is gone,
    /// assuming only the last write is damaged (DQ00).
    Torn,
    /// A person reset the forgotten mark: a message that was done and
    /// forgotten may be accepted again.
    MarkReset,
    /// The log was salvaged: any number of records may be gone.
    Salvaged,
}

/// What `open` found and did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reopened {
    /// Attempts that had begun and are now in doubt.
    pub in_doubt: Vec<Key>,
    /// What the log recovery found.
    pub recovery: Recovery,
}

/// Why an operation failed. `E` is the medium's error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LedgerError<E> {
    /// The log failed. Whether the change happened is **unknown**; reopen.
    Log(LogError<E>),
    /// No room; nothing changed.
    Full,
    /// A length is over its limit.
    TooLarge,
    /// The limits cannot work together.
    BadConfig,
    /// No such entry.
    NotFound,
    /// The entry's state does not allow this.
    NotAllowed {
        /// Where it is.
        state: EntryState,
    },
    /// The token is not for the attempt in progress: its attempt is over, or
    /// another run of the ledger gave it out.
    StaleToken,
    /// Too many keys are remembered.
    KeyTableFull,
    /// A record of a kind this version does not know.
    UnknownRecord,
    /// A record that is damaged or does not follow from those before it.
    BadRecord,
    /// The [`NonceSource`] gave no usable number, so no run was started.
    NoNonce,
}
