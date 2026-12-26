//! The byte form of every transition.
//!
//! `version u8 = 2 | type u8 | body`, little-endian, variable fields length
//! prefixed, **strict**: nothing may be left over, every length is bounded by
//! the bytes present, and an unknown type or version is an error, never
//! skipped. One record is one transition. Version 1 logs (which also guarded
//! effects) are refused as unknown.

use alloc::vec::Vec;

use idempotency_store::{decode_op, encode_op, Fingerprint, Key, Op};
use schedule_policy::{Cost, ItemId, Priority, WallSecs};

use crate::types::{
    CompactKey, DeadReason, DeliveryState, HoldReason, Loss, MessageState, SubscriptionId, TopicId,
};

const VERSION: u8 = 2;

/// What a publish says, and what a snapshot keeps of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Envelope {
    pub id: ItemId,
    pub topic: TopicId,
    pub priority: Priority,
    pub deadline: Option<WallSecs>,
    pub cost: Cost,
    pub expires: Option<WallSecs>,
    pub latest: Option<(CompactKey, u64)>,
    pub key: Key,
    pub fp: Fingerprint,
    pub replay_of: Option<(ItemId, Option<SubscriptionId>)>,
    pub meta: Vec<u8>,
}

/// One delivery, as stored.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Delivery {
    pub state: DeliveryState,
    pub failures: u8,
    pub fence: u64,
    pub hold: Option<HoldReason>,
}

impl Delivery {
    /// Whether a newer message of the same compact key must wait: this one is
    /// out, or is held because it may have been (and may still be worked on).
    pub(crate) fn keeps_key_busy(&self) -> bool {
        use DeliveryState::{Acked, Discarded, Leased, Owned, Superseded};
        let ended = matches!(self.state, Acked | Superseded | Discarded);
        let maybe = self.hold.is_some_and(HoldReason::maybe_delivered);
        matches!(self.state, Leased | Owned) || (maybe && !ended)
    }

    /// Whether this delivery may have been made already.
    pub(crate) fn maybe_delivered(&self) -> bool {
        self.hold.is_some_and(HoldReason::maybe_delivered)
    }

    /// A back-off hold is about waiting, so it ends when the delivery stops
    /// waiting. A torn hold stays until a person lifts it.
    pub(crate) fn drop_stale_backoff(&mut self) {
        if self.hold == Some(HoldReason::Backoff) && self.state != DeliveryState::Waiting {
            self.hold = None;
        }
    }
}

/// Deliveries by subscription; `None` while the topic has none.
pub(crate) type Deliveries = Vec<(Option<SubscriptionId>, Delivery)>;

/// A whole live message, in a snapshot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct MessageRec {
    pub env: Envelope,
    pub expired: bool,
    /// The fence of the latest lease of any delivery.
    pub fences: u64,
    pub deliveries: Deliveries,
    pub payload: Vec<u8>,
}

/// What is remembered of an ended message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Summary {
    pub id: ItemId,
    pub topic: TopicId,
    pub state: MessageState,
    /// The fences that were accepted, so that a repeated `ack` is answered.
    pub acked: Vec<(Option<SubscriptionId>, u64)>,
    pub meta: Vec<u8>,
}

/// One record. `at` is the wall time, if a clock is present: what a publish
/// key completes at, and when a delivery died.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Record {
    Open {
        epoch: u64,
        at: Option<u64>,
        /// Never 0: chosen when the queue was made, or at its last loss.
        incarnation: u64,
    },
    Publish {
        env: Envelope,
        at: Option<u64>,
        payload: Vec<u8>,
    },
    Subscribe {
        topic: TopicId,
        subscription: SubscriptionId,
    },
    Claim {
        id: ItemId,
        subscription: SubscriptionId,
        fence: u64,
    },
    Release {
        id: ItemId,
        subscription: SubscriptionId,
        hold: Option<HoldReason>,
        at: Option<u64>,
    },
    Unhold {
        id: ItemId,
        subscription: SubscriptionId,
    },
    Ack {
        id: ItemId,
        subscription: SubscriptionId,
        hold_key: bool,
        at: Option<u64>,
    },
    Complete {
        id: ItemId,
        subscription: SubscriptionId,
        at: Option<u64>,
    },
    Cancel {
        id: ItemId,
        at: Option<u64>,
    },
    Reprioritize {
        id: ItemId,
        priority: Priority,
        deadline: Option<WallSecs>,
    },
    Transfer {
        id: ItemId,
        topic: TopicId,
        at: Option<u64>,
    },
    LeaseExpired {
        id: ItemId,
        subscription: SubscriptionId,
        /// The topic's policy was to hold it.
        hold: bool,
        at: Option<u64>,
    },
    Expire {
        id: ItemId,
        at: Option<u64>,
    },
    Exhaust {
        id: ItemId,
        subscription: SubscriptionId,
        at: Option<u64>,
    },
    Discard {
        id: ItemId,
        subscription: Option<SubscriptionId>,
        at: Option<u64>,
    },
    ExpireKey {
        key: Key,
    },
    Message(MessageRec),
    Meta {
        next_id: u64,
        epoch: u64,
        /// Which incarnation ids and tokens belong to; 0 until a first loss.
        incarnation: u64,
        /// The owner tag, 1..=[`MAX_OWNER`] bytes, if claimed.
        owner: Option<Vec<u8>>,
        /// Losses not yet acknowledged, at most one per cause.
        losses: Vec<Loss>,
    },
    Key {
        op: Op,
    },
    History(Summary),
    Subscriber {
        topic: TopicId,
        subscription: SubscriptionId,
    },
    Latest {
        topic: TopicId,
        key: CompactKey,
        sequence: u64,
    },
    /// A caller has seen the losses; forget them.
    LossesSeen,
}

impl Record {
    /// Snapshot records appear only in a snapshot, and no others do.
    pub(crate) fn is_snapshot(&self) -> bool {
        matches!(
            self,
            Record::Message(_)
                | Record::Meta { .. }
                | Record::Key { .. }
                | Record::History(_)
                | Record::Subscriber { .. }
                | Record::Latest { .. }
        )
    }
}

// ── Encoding ────────────────────────────────────────────────────────────────

struct Writer<'a>(&'a mut Vec<u8>);

impl Writer<'_> {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn flag(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    fn hold(&mut self, v: Option<HoldReason>) {
        self.u8(match v {
            None => 0,
            Some(HoldReason::Backoff) => 1,
            Some(HoldReason::Torn) => 2,
            Some(HoldReason::Lapsed) => 4,
            Some(HoldReason::Salvaged) => 3,
        });
    }
    fn opt64(&mut self, v: Option<u64>) {
        self.flag(v.is_some());
        if let Some(v) = v {
            self.u64(v);
        }
    }
    /// A field of at most 255 bytes (names and keys).
    fn short(&mut self, v: &[u8]) {
        self.u8(v.len() as u8);
        self.0.extend_from_slice(v);
    }
    /// A field of at most 65,535 bytes.
    fn medium(&mut self, v: &[u8]) {
        self.u16(v.len() as u16);
        self.0.extend_from_slice(v);
    }
    fn long(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v);
    }
    /// An absent subscription is a name of no bytes.
    fn maybe(&mut self, v: &Option<SubscriptionId>) {
        self.short(v.as_ref().map_or(&[][..], SubscriptionId::as_bytes));
    }
    /// One delivery of one message.
    fn of(&mut self, id: ItemId, subscription: &SubscriptionId) {
        self.u64(id.0);
        self.short(subscription.as_bytes());
    }
    fn envelope(&mut self, e: &Envelope) {
        self.u64(e.id.0);
        self.short(e.topic.as_bytes());
        self.u16(e.priority.0);
        self.opt64(e.deadline.map(|d| d.0));
        self.u32(e.cost.0);
        self.opt64(e.expires.map(|d| d.0));
        self.flag(e.latest.is_some());
        if let Some((key, sequence)) = &e.latest {
            self.short(key.as_bytes());
            self.u64(*sequence);
        }
        self.short(e.key.as_bytes());
        self.0.extend_from_slice(&e.fp.0);
        self.flag(e.replay_of.is_some());
        if let Some((id, subscription)) = &e.replay_of {
            self.u64(id.0);
            self.maybe(subscription);
        }
        self.medium(&e.meta);
    }
}

fn state_code(state: MessageState) -> u8 {
    match state {
        MessageState::Live => 0,
        MessageState::Acked => 1,
        MessageState::Cancelled => 2,
        MessageState::Superseded => 3,
        MessageState::Discarded => 4,
    }
}

pub(crate) fn state_of(code: u8) -> Option<MessageState> {
    [
        MessageState::Live,
        MessageState::Acked,
        MessageState::Cancelled,
        MessageState::Superseded,
        MessageState::Discarded,
    ]
    .get(usize::from(code))
    .copied()
}

pub(crate) fn state_byte(state: MessageState) -> u8 {
    state_code(state)
}

impl Record {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = Writer(&mut out);
        w.u8(VERSION);
        match self {
            Record::Open {
                epoch,
                at,
                incarnation,
            } => {
                w.u8(1);
                w.u64(*epoch);
                w.opt64(*at);
                w.u64(*incarnation);
            }
            Record::Publish { env, at, payload } => {
                w.u8(2);
                w.envelope(env);
                w.opt64(*at);
                w.long(payload);
            }
            Record::Subscribe {
                topic,
                subscription,
            } => {
                w.u8(3);
                w.short(topic.as_bytes());
                w.short(subscription.as_bytes());
            }
            Record::Claim {
                id,
                subscription,
                fence,
            } => {
                w.u8(4);
                w.of(*id, subscription);
                w.u64(*fence);
            }
            Record::Release {
                id,
                subscription,
                hold,
                at,
            } => {
                w.u8(5);
                w.of(*id, subscription);
                w.hold(*hold);
                w.opt64(*at);
            }
            Record::Unhold { id, subscription } => {
                w.u8(6);
                w.of(*id, subscription);
            }
            Record::Ack {
                id,
                subscription,
                hold_key,
                at,
            } => {
                w.u8(7);
                w.of(*id, subscription);
                w.flag(*hold_key);
                w.opt64(*at);
            }
            Record::Complete {
                id,
                subscription,
                at,
            } => {
                w.u8(8);
                w.of(*id, subscription);
                w.opt64(*at);
            }
            Record::Cancel { id, at } => {
                w.u8(9);
                w.u64(id.0);
                w.opt64(*at);
            }
            Record::Reprioritize {
                id,
                priority,
                deadline,
            } => {
                w.u8(10);
                w.u64(id.0);
                w.u16(priority.0);
                w.opt64(deadline.map(|d| d.0));
            }
            Record::Transfer { id, topic, at } => {
                w.u8(11);
                w.u64(id.0);
                w.short(topic.as_bytes());
                w.opt64(*at);
            }
            Record::LeaseExpired {
                id,
                subscription,
                hold,
                at,
            } => {
                w.u8(12);
                w.of(*id, subscription);
                w.flag(*hold);
                w.opt64(*at);
            }
            Record::Expire { id, at } => {
                w.u8(13);
                w.u64(id.0);
                w.opt64(*at);
            }
            Record::Exhaust {
                id,
                subscription,
                at,
            } => {
                w.u8(14);
                w.of(*id, subscription);
                w.opt64(*at);
            }
            Record::Discard {
                id,
                subscription,
                at,
            } => {
                w.u8(15);
                w.u64(id.0);
                w.maybe(subscription);
                w.opt64(*at);
            }
            Record::LossesSeen => w.u8(23),
            Record::ExpireKey { key } => {
                w.u8(16);
                encode_op(&Op::Expire { key: key.clone() }, w.0);
            }
            Record::Message(m) => {
                w.u8(17);
                w.envelope(&m.env);
                w.flag(m.expired);
                w.u64(m.fences);
                w.u8(m.deliveries.len() as u8);
                for (subscription, d) in &m.deliveries {
                    w.maybe(subscription);
                    match d.state {
                        DeliveryState::Waiting => w.u8(0),
                        DeliveryState::Leased => w.u8(1),
                        DeliveryState::Owned => w.u8(2),
                        DeliveryState::Acked => w.u8(3),
                        DeliveryState::Superseded => w.u8(4),
                        DeliveryState::Discarded => w.u8(5),
                        DeliveryState::Dead { reason, at } => {
                            w.u8(6);
                            w.flag(reason == DeadReason::TooManyAttempts);
                            w.opt64(at.map(|t| t.0));
                        }
                    }
                    w.u8(d.failures);
                    w.u64(d.fence);
                    w.hold(d.hold);
                }
                w.long(&m.payload);
            }
            Record::Meta {
                next_id,
                epoch,
                incarnation,
                owner,
                losses,
            } => {
                w.u8(18);
                w.u64(*next_id);
                w.u64(*epoch);
                w.u64(*incarnation);
                w.flag(owner.is_some());
                if let Some(owner) = owner {
                    w.short(owner);
                }
                // At most one per cause, so two.
                w.u8(losses.len() as u8);
                for loss in losses {
                    w.hold(Some(loss.cause));
                    w.u32(loss.discarded_bytes);
                    w.u64(loss.epoch);
                }
            }
            Record::Key { op } => {
                w.u8(19);
                encode_op(op, w.0);
            }
            Record::History(s) => {
                w.u8(20);
                w.u64(s.id.0);
                w.short(s.topic.as_bytes());
                w.u8(state_code(s.state));
                w.u8(s.acked.len() as u8);
                for (subscription, fence) in &s.acked {
                    w.maybe(subscription);
                    w.u64(*fence);
                }
                w.medium(&s.meta);
            }
            Record::Subscriber {
                topic,
                subscription,
            } => {
                w.u8(21);
                w.short(topic.as_bytes());
                w.short(subscription.as_bytes());
            }
            Record::Latest {
                topic,
                key,
                sequence,
            } => {
                w.u8(22);
                w.short(topic.as_bytes());
                w.short(key.as_bytes());
                w.u64(*sequence);
            }
        }
        out
    }
}

// ── Decoding ────────────────────────────────────────────────────────────────

/// Why bytes are not a record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DecodeError {
    /// A version or type this code does not know.
    Unknown,
    /// Anything else: short, long, or a value out of bounds.
    Bad,
}

/// A cursor that cannot run off the end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if n > self.0.len() {
            return Err(DecodeError::Bad);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn flag(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError::Bad),
        }
    }
    fn hold(&mut self) -> Result<Option<HoldReason>, DecodeError> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(HoldReason::Backoff)),
            2 => Ok(Some(HoldReason::Torn)),
            3 => Ok(Some(HoldReason::Salvaged)),
            4 => Ok(Some(HoldReason::Lapsed)),
            _ => Err(DecodeError::Bad),
        }
    }
    fn losses(&mut self) -> Result<Vec<Loss>, DecodeError> {
        let mut losses: Vec<Loss> = Vec::new();
        for _ in 0..self.u8()? {
            let cause = match self.hold()? {
                Some(cause @ (HoldReason::Torn | HoldReason::Salvaged)) => cause,
                _ => return Err(DecodeError::Bad),
            };
            // One spelling: by cause, each once.
            if losses.last().is_some_and(|last| last.cause >= cause) {
                return Err(DecodeError::Bad);
            }
            losses.push(Loss {
                cause,
                discarded_bytes: self.u32()?,
                epoch: self.u64()?,
            });
        }
        Ok(losses)
    }
    fn opt64(&mut self) -> Result<Option<u64>, DecodeError> {
        Ok(match self.flag()? {
            true => Some(self.u64()?),
            false => None,
        })
    }
    fn time(&mut self) -> Result<Option<WallSecs>, DecodeError> {
        Ok(self.opt64()?.map(WallSecs))
    }
    fn short(&mut self) -> Result<&'a [u8], DecodeError> {
        let n = usize::from(self.u8()?);
        self.take(n)
    }
    fn id(&mut self) -> Result<ItemId, DecodeError> {
        Ok(ItemId(self.u64()?))
    }
    fn topic(&mut self) -> Result<TopicId, DecodeError> {
        TopicId::new(self.short()?).ok_or(DecodeError::Bad)
    }
    fn subscription(&mut self) -> Result<SubscriptionId, DecodeError> {
        SubscriptionId::new(self.short()?).ok_or(DecodeError::Bad)
    }
    fn maybe(&mut self) -> Result<Option<SubscriptionId>, DecodeError> {
        match self.short()? {
            [] => Ok(None),
            bytes => SubscriptionId::new(bytes).map(Some).ok_or(DecodeError::Bad),
        }
    }
    fn compact_key(&mut self) -> Result<CompactKey, DecodeError> {
        CompactKey::new(self.short()?).ok_or(DecodeError::Bad)
    }
    fn key(&mut self) -> Result<Key, DecodeError> {
        Key::new(self.short()?).ok_or(DecodeError::Bad)
    }
    fn medium(&mut self) -> Result<Vec<u8>, DecodeError> {
        let n = usize::from(self.u16()?);
        Ok(self.take(n)?.to_vec())
    }
    fn long(&mut self) -> Result<Vec<u8>, DecodeError> {
        let n = usize::try_from(self.u32()?).map_err(|_| DecodeError::Bad)?;
        Ok(self.take(n)?.to_vec())
    }
    /// The owner tag: 1..=[`MAX_OWNER`] bytes.
    fn owner(&mut self) -> Result<Vec<u8>, DecodeError> {
        let bytes = self.short()?;
        match bytes.len() {
            1..=MAX_OWNER => Ok(bytes.to_vec()),
            _ => Err(DecodeError::Bad),
        }
    }
    /// The rest of the record, as one idempotency op.
    fn table_op(&mut self) -> Result<Op, DecodeError> {
        let op = decode_op(self.0).map_err(|_| DecodeError::Bad)?;
        self.0 = &[];
        Ok(op)
    }
    fn envelope(&mut self) -> Result<Envelope, DecodeError> {
        Ok(Envelope {
            id: self.id()?,
            topic: self.topic()?,
            priority: Priority(self.u16()?),
            deadline: self.time()?,
            cost: Cost(self.u32()?),
            expires: self.time()?,
            latest: match self.flag()? {
                true => Some((self.compact_key()?, self.u64()?)),
                false => None,
            },
            key: self.key()?,
            fp: Fingerprint(self.array()?),
            replay_of: match self.flag()? {
                true => Some((self.id()?, self.maybe()?)),
                false => None,
            },
            meta: self.medium()?,
        })
    }
    fn delivery(&mut self) -> Result<(Option<SubscriptionId>, Delivery), DecodeError> {
        let subscription = self.maybe()?;
        let state = match self.u8()? {
            0 => DeliveryState::Waiting,
            1 => DeliveryState::Leased,
            2 => DeliveryState::Owned,
            3 => DeliveryState::Acked,
            4 => DeliveryState::Superseded,
            5 => DeliveryState::Discarded,
            6 => DeliveryState::Dead {
                reason: match self.flag()? {
                    true => DeadReason::TooManyAttempts,
                    false => DeadReason::Expired,
                },
                at: self.time()?,
            },
            _ => return Err(DecodeError::Bad),
        };
        let delivery = Delivery {
            state,
            failures: self.u8()?,
            fence: self.u64()?,
            hold: self.hold()?,
        };
        Ok((subscription, delivery))
    }

    fn body(&mut self, kind: u8) -> Result<Record, DecodeError> {
        Ok(match kind {
            1 => Record::Open {
                epoch: self.u64()?,
                at: self.opt64()?,
                incarnation: self.u64()?,
            },
            2 => Record::Publish {
                env: self.envelope()?,
                at: self.opt64()?,
                payload: self.long()?,
            },
            3 => Record::Subscribe {
                topic: self.topic()?,
                subscription: self.subscription()?,
            },
            4 => Record::Claim {
                id: self.id()?,
                subscription: self.subscription()?,
                fence: self.u64()?,
            },
            5 => Record::Release {
                id: self.id()?,
                subscription: self.subscription()?,
                hold: self.hold()?,
                at: self.opt64()?,
            },
            6 => Record::Unhold {
                id: self.id()?,
                subscription: self.subscription()?,
            },
            7 => Record::Ack {
                id: self.id()?,
                subscription: self.subscription()?,
                hold_key: self.flag()?,
                at: self.opt64()?,
            },
            8 => Record::Complete {
                id: self.id()?,
                subscription: self.subscription()?,
                at: self.opt64()?,
            },
            9 => Record::Cancel {
                id: self.id()?,
                at: self.opt64()?,
            },
            10 => Record::Reprioritize {
                id: self.id()?,
                priority: Priority(self.u16()?),
                deadline: self.time()?,
            },
            11 => Record::Transfer {
                id: self.id()?,
                topic: self.topic()?,
                at: self.opt64()?,
            },
            12 => Record::LeaseExpired {
                id: self.id()?,
                subscription: self.subscription()?,
                hold: self.flag()?,
                at: self.opt64()?,
            },
            13 => Record::Expire {
                id: self.id()?,
                at: self.opt64()?,
            },
            14 => Record::Exhaust {
                id: self.id()?,
                subscription: self.subscription()?,
                at: self.opt64()?,
            },
            15 => Record::Discard {
                id: self.id()?,
                subscription: self.maybe()?,
                at: self.opt64()?,
            },
            16 => match self.table_op()? {
                Op::Expire { key } => Record::ExpireKey { key },
                _ => return Err(DecodeError::Bad),
            },
            17 => {
                let env = self.envelope()?;
                let expired = self.flag()?;
                let fences = self.u64()?;
                let mut deliveries = Vec::new();
                for _ in 0..self.u8()? {
                    deliveries.push(self.delivery()?);
                }
                // One spelling: by subscription, each once.
                if !deliveries.windows(2).all(|w| w[0].0 < w[1].0) {
                    return Err(DecodeError::Bad);
                }
                Record::Message(MessageRec {
                    env,
                    expired,
                    fences,
                    deliveries,
                    payload: self.long()?,
                })
            }
            18 => Record::Meta {
                next_id: self.u64()?,
                epoch: self.u64()?,
                incarnation: self.u64()?,
                owner: match self.flag()? {
                    true => Some(self.owner()?),
                    false => None,
                },
                losses: self.losses()?,
            },
            19 => match self.table_op()? {
                op @ (Op::Begin { .. } | Op::Complete { .. }) => Record::Key { op },
                _ => return Err(DecodeError::Bad),
            },
            20 => {
                let id = self.id()?;
                let topic = self.topic()?;
                let state = state_of(self.u8()?).ok_or(DecodeError::Bad)?;
                let mut acked = Vec::new();
                for _ in 0..self.u8()? {
                    acked.push((self.maybe()?, self.u64()?));
                }
                Record::History(Summary {
                    id,
                    topic,
                    state,
                    acked,
                    meta: self.medium()?,
                })
            }
            21 => Record::Subscriber {
                topic: self.topic()?,
                subscription: self.subscription()?,
            },
            22 => Record::Latest {
                topic: self.topic()?,
                key: self.compact_key()?,
                sequence: self.u64()?,
            },
            23 => Record::LossesSeen,
            _ => return Err(DecodeError::Unknown),
        })
    }
}

/// The record in `bytes`, which must be exactly one.
pub(crate) fn decode(bytes: &[u8]) -> Result<Record, DecodeError> {
    let mut r = Reader(bytes);
    if r.u8()? != VERSION {
        return Err(DecodeError::Unknown);
    }
    let kind = r.u8()?;
    let record = r.body(kind)?;
    match r.0.is_empty() {
        true => Ok(record),
        false => Err(DecodeError::Bad),
    }
}

// ── Sizes, for the space promise ────────────────────────────────────────────

/// The longest a snapshot record of a message can ever become: every optional
/// field present, the longest names, and every delivery it may have.
pub(crate) fn worst_message(key: usize, meta: usize, subs: usize, payload: usize) -> usize {
    // A delivery: name, a dead state with its time, failures and fence.
    200 + key + meta + subs.max(1) * 54 + payload
}

/// The longest history record.
pub(crate) fn worst_history(max_meta: usize, subs: usize) -> usize {
    47 + subs.max(1) * 41 + max_meta
}

/// The longest key record.
pub(crate) const WORST_KEY: usize = 122;
/// The longest subscriber record.
pub(crate) const WORST_SUBSCRIBER: usize = 68;
/// The longest latest-sequence record.
pub(crate) const WORST_LATEST: usize = 76;

/// The meta record without an owner tag.
pub(crate) const META: usize = 27 + 1 + 2 * 13;
/// The longest owner tag.
pub const MAX_OWNER: usize = 32;
