//! The vocabulary of the public API (DQ02 revision 2).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use idempotency_store::{Fingerprint, Key, Retention};
use mono_clock::Ticks;
use record_log::{LogError, Recovery};
use schedule_policy::{Cost, IndexConfig, OrderingPolicy, Priority, WallSecs};

/// A message's identity.
///
/// `number` is its place in the publish order. `incarnation` changes every
/// time an open finds that the log lost records, because numbers and fences
/// may then be given out a second time: an id or token from before is refused
/// ([`QueueError::StaleIncarnation`]) rather than obeyed for a different
/// message. List the messages again to get current ids.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct MessageId {
    /// The publish order.
    pub number: u64,
    /// 0 until the first loss.
    pub incarnation: u64,
}

impl MessageId {
    /// The id of message `number` in a queue that has never lost a record.
    pub const fn first(number: u64) -> Self {
        MessageId {
            number,
            incarnation: 0,
        }
    }
}

/// Where the queue gets a new incarnation: a random number. It must not
/// repeat across restarts, so the operating system's random source, not a
/// counter or a seeded generator. The queue never reads one itself.
pub trait NonceSource {
    /// A fresh value, or `None` if there is none to be had.
    fn nonce(&mut self) -> Option<u64>;
}

/// A destination. Opaque, 1 to 32 bytes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct TopicId(Vec<u8>);

impl TopicId {
    /// Longest name accepted.
    pub const MAX: usize = 32;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty() && bytes.len() <= Self::MAX).then(|| TopicId(bytes.to_vec()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A durable subscriber name on a topic; its consumers compete. Opaque, 1 to 32 bytes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SubscriptionId(Vec<u8>);

impl SubscriptionId {
    /// Longest name accepted.
    pub const MAX: usize = 32;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty() && bytes.len() <= Self::MAX).then(|| SubscriptionId(bytes.to_vec()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Latest wins within it, and one of it is out at a time. Opaque, 1 to 32 bytes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct CompactKey(Vec<u8>);

impl CompactKey {
    /// Longest name accepted.
    pub const MAX: usize = 32;

    /// `None` if the length is out of bounds.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty() && bytes.len() <= Self::MAX).then(|| CompactKey(bytes.to_vec()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// When a keyed message stops occupying its key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyRelease {
    /// Acknowledgement ends it.
    OnAck,
    /// Acknowledgement makes the delivery `Owned`; only `complete` ends it.
    OnComplete,
}

/// What becomes of a delivery whose lease ends without an answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LapsePolicy {
    /// It is held ([`HoldReason::Lapsed`]) until somebody calls
    /// [`unhold`](crate::Queue::unhold). Nothing that may have been done is
    /// done again by itself.
    #[default]
    Hold,
    /// It is offered again after the back-off: **at-least-once**, so the
    /// consumer must cope with doing the same message twice. Only for work
    /// that is safe to repeat.
    Redeliver,
}

/// Configuration of one topic, injected at open and not stored.
#[derive(Clone, Debug)]
pub struct TopicSettings {
    /// Most leases one subscription holds at once.
    pub max_in_flight: u16,
    /// Leases that may end unacknowledged before a delivery is dead.
    pub max_attempts: u8,
    /// Wait after the first such lease; doubles, at most 64 times.
    pub backoff: Duration,
    /// When a keyed message frees its key.
    pub key_release: KeyRelease,
    /// What a lease that ends without an answer leads to.
    pub lapse: LapsePolicy,
    /// Bounds of each subscription's ready index; `capacity` bounds the
    /// messages waiting for it.
    pub index: IndexConfig,
}

/// How each topic is configured and ordered.
pub trait TopicPolicies {
    /// The settings of `topic`.
    fn settings(&self, topic: &TopicId) -> TopicSettings;
    /// The order of `topic`.
    fn policy(&self, topic: &TopicId) -> Box<dyn OrderingPolicy>;
}

/// The two clocks: monotonic for leases and backoff, wall for expiry and for
/// everything else that must mean the same thing after a restart.
pub trait TimeSource {
    /// Monotonic time.
    fn mono(&mut self) -> Ticks;
    /// Seconds from a source that survives restarts, if there is one.
    fn wall(&mut self) -> Option<WallSecs>;
}

/// Limits of a queue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct QueueConfig {
    /// Most messages not yet ended.
    pub max_messages: u32,
    /// Most topics with subscriptions.
    pub max_topics: u16,
    /// Most subscriptions of one topic.
    pub max_subscriptions: u8,
    /// Most compact keys ever seen.
    pub max_compact_keys: u32,
    /// Longest `meta`.
    pub max_meta: u16,
    /// Longest payload (64 KiB is a sensible default).
    pub max_payload: u32,
    /// How long a lease lasts when `claim_next` does not say; `None` for ever.
    pub lease: Option<Duration>,
    /// How long publish keys are remembered.
    pub retention: Retention,
    /// Ended messages still visible to `get` and `messages`.
    pub history: u16,
}

/// A message to publish.
#[derive(Clone, Debug)]
pub struct Publish<'a> {
    /// Names this request, so that a retry is recognised.
    pub key: Key,
    /// The caller's digest of the request.
    pub fingerprint: Fingerprint,
    /// Where it goes.
    pub topic: TopicId,
    /// How urgent.
    pub priority: Priority,
    /// When it is wanted by; orders, expires nothing.
    pub deadline: Option<WallSecs>,
    /// How much effort.
    pub cost: Cost,
    /// Deliver by this wall time.
    pub expires: Option<WallSecs>,
    /// Latest wins: a key and its sequence.
    pub latest: Option<(CompactKey, u64)>,
    /// Small caller data kept in memory.
    pub meta: &'a [u8],
    /// The message itself; stays on the medium.
    pub payload: &'a [u8],
}

/// The answer to `publish` and `replay`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Published {
    /// Stored (and durable).
    New(MessageId),
    /// The same request again: the message it made, and where that is now.
    Duplicate(MessageId, MessageState),
    /// The publish key is in use for a different request.
    Conflict,
    /// A higher sequence of its compact key has been seen; nothing written.
    Superseded,
}

/// What `replay` publishes a dead letter as.
#[derive(Clone, Debug)]
pub struct Replay {
    /// The new publish key.
    pub key: Key,
    /// The caller's digest of the request.
    pub fingerprint: Fingerprint,
    /// The new deliver-by time.
    pub expires: Option<WallSecs>,
}

/// Where a whole message is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum MessageState {
    /// Some delivery is still to be made or decided.
    Live,
    /// Acknowledged (terminal).
    Acked,
    /// Withdrawn by its publisher (terminal).
    Cancelled,
    /// Replaced by a later message of its key (terminal).
    Superseded,
    /// Given up by a person (terminal).
    Discarded,
}

impl MessageState {
    /// Nothing leads out of a terminal state.
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Live)
    }
}

/// Why a delivery is a dead letter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeadReason {
    /// Its deliver-by time passed.
    Expired,
    /// Too many leases ended unacknowledged.
    TooManyAttempts,
}

/// Why a delivery is held: not offered, and not replayed, until somebody
/// calls [`unhold`](crate::Queue::unhold). Ordered from weakest to strongest:
/// a hold is only ever replaced by a stronger one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum HoldReason {
    /// A consumer gave it back and asked for it to wait.
    Backoff,
    /// Its lease ended without an answer (the time ran out, or the process
    /// stopped), so the consumer may have done the work already. See
    /// [`LapsePolicy`].
    Lapsed,
    /// The last write was interrupted, so records about this delivery may be
    /// gone: it may have been delivered, acknowledged or withdrawn already.
    /// **Only a person, or the consumer's own record of what it did, may lift
    /// this.** Never lift it from a retry loop.
    Torn,
    /// Records were cut from a damaged log, any number of them. The same rule
    /// as [`HoldReason::Torn`] applies.
    Salvaged,
}

impl HoldReason {
    /// Whether the message may have been delivered already.
    pub fn maybe_delivered(self) -> bool {
        self != Self::Backoff
    }
}

/// Records that the log lost, kept until
/// [`acknowledge_losses`](crate::Queue::acknowledge_losses).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Loss {
    /// [`HoldReason::Torn`] or [`HoldReason::Salvaged`].
    pub cause: HoldReason,
    /// Bytes dropped, added over every loss of this cause. A salvage that was
    /// interrupted and repeated may report 0.
    pub discarded_bytes: u32,
    /// The epoch of the latest open that found such a loss.
    pub epoch: u64,
}

/// Where one delivery is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeliveryState {
    /// To be offered, unless it is held ([`DeliveryView::hold`]).
    Waiting,
    /// Somebody has the right to acknowledge it.
    Leased,
    /// Acknowledged; its compact key is still occupied.
    Owned,
    /// Done with.
    Acked,
    /// Replaced by a later message of its key.
    Superseded,
    /// A person gave up on it.
    Discarded,
    /// A dead letter, awaiting a person.
    Dead {
        /// Why.
        reason: DeadReason,
        /// Wall time, if there was a clock.
        at: Option<WallSecs>,
    },
}

impl DeliveryState {
    /// Nothing more will happen to it.
    pub fn is_settled(self) -> bool {
        matches!(self, Self::Acked | Self::Superseded | Self::Discarded)
    }
}

/// One delivery as seen from outside.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeliveryView {
    /// Whose; `None` while the topic has no subscription.
    pub subscription: Option<SubscriptionId>,
    /// Where it is.
    pub state: DeliveryState,
    /// Leases that ended unacknowledged.
    pub failures: u8,
    /// The fence of its latest lease; 0 before any.
    pub fence: u64,
    /// Why it is held, if it is.
    pub hold: Option<HoldReason>,
}

/// A message as seen from outside. Ended messages keep only the summary
/// fields.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MessageView {
    /// Which message; also its publish order.
    pub id: MessageId,
    /// Where it was published.
    pub topic: TopicId,
    /// Where it is.
    pub state: MessageState,
    /// Its priority.
    pub priority: Priority,
    /// Its deadline.
    pub deadline: Option<WallSecs>,
    /// Its cost.
    pub cost: Cost,
    /// Its deliver-by time.
    pub expires: Option<WallSecs>,
    /// The queue has seen that time pass.
    pub expired: bool,
    /// Its compact key and sequence.
    pub latest: Option<(CompactKey, u64)>,
    /// The dead letter it replays.
    pub replay_of: Option<MessageId>,
    /// The publisher's small data.
    pub meta: Vec<u8>,
    /// Its deliveries, by subscription.
    pub deliveries: Vec<DeliveryView>,
}

/// A dead letter, listed for a person.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeadLetter {
    /// The message.
    pub id: MessageId,
    /// Whose delivery.
    pub subscription: Option<SubscriptionId>,
    /// Why.
    pub reason: DeadReason,
    /// Leases that ended unacknowledged.
    pub failures: u8,
    /// When, if there was a clock.
    pub at: Option<WallSecs>,
    /// Why it is held, if it is. A [`HoldReason::Torn`] dead letter cannot be
    /// replayed until `unhold`.
    pub hold: Option<HoldReason>,
}

/// Narrows what `claim_next` may return.
#[derive(Clone, Copy, Default)]
pub struct ClaimOptions<'a> {
    /// This lease's length; `None` for the configured one.
    pub lease: Option<Duration>,
    /// Only messages costing at most this.
    pub budget: Option<Cost>,
    /// Only messages this accepts.
    pub accept: Option<&'a dyn Fn(&MessageView) -> bool>,
}

/// The answer to `claim_next`.
#[derive(Clone, PartialEq, Eq, Debug)]
#[allow(clippy::large_enum_variant)] // one short-lived answer, matched at once
pub enum Claim {
    /// This delivery is now yours.
    Message(Claimed),
    /// Nothing is waiting.
    Empty,
    /// Something is waiting, but nothing eligible now (backing off, its
    /// compact key occupied, or outside the options).
    NoneEligible {
        /// The index gave up before looking at everything.
        scan_limited: bool,
    },
    /// `max_in_flight` leases are out already.
    AtCapacity,
}

/// A leased message and the right to acknowledge it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Claimed {
    /// Present this to act on the lease.
    pub token: ClaimToken,
    /// The message as claimed.
    pub view: MessageView,
}

/// The right to act on one lease. Stale once that lease ends.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClaimToken {
    /// The message.
    pub id: MessageId,
    /// Whose delivery.
    pub subscription: SubscriptionId,
    /// Rises with every lease of the message.
    pub fence: u64,
}

/// Something `maintain` did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    /// A lease lapsed; the delivery returned.
    LeaseReturned(MessageId, SubscriptionId),
    /// A delivery became a dead letter.
    DeadLettered(MessageId, Option<SubscriptionId>, DeadReason),
}

/// What `open` found and did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reopened {
    /// Leases that were out and are over.
    pub returned: Vec<(MessageId, SubscriptionId)>,
    /// What the log recovery found.
    pub recovery: Recovery,
}

/// Why an operation failed. `E` is the medium's error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QueueError<E> {
    /// The log failed. Whether the change happened is **unknown**; reopen.
    Log(LogError<E>),
    /// No room; nothing changed.
    Full,
    /// A length is over its limit.
    TooLarge,
    /// The limits cannot work together.
    BadConfig,
    /// No such message, subscription or delivery.
    NotFound,
    /// The delivery or message state does not allow this.
    NotAllowed,
    /// The lease has ended.
    StaleClaim,
    /// Too many publish keys are remembered.
    KeyTableFull,
    /// A record of a kind this version does not know.
    UnknownRecord,
    /// A record that is damaged or does not follow from those before it.
    BadRecord,
    /// The id or token is from before records were lost.
    StaleIncarnation,
    /// A loss needs a new incarnation and the [`NonceSource`] gave none.
    /// Nothing was written.
    NoNonce,
    /// The queue belongs to someone else (or was used without an owner).
    OtherOwner,
    /// What the log already holds cannot be compacted within the space there
    /// is (smaller limits than before, or segments used up by a salvage).
    /// Nothing was appended, and a reported loss is reported again; open with
    /// more space.
    NoRoom,
}
