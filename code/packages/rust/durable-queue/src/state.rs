//! The pure state machine: what the records mean.
//!
//! The state after replay is a function of the records alone. [`State::check`]
//! is the **only** table of legal transitions; the live methods ask it before
//! writing a record and replay asks it again before applying one, so the two
//! cannot drift apart.
//!
//! ```text
//!   record          a delivery from        to
//!   Publish         (none)                 Waiting, one per subscription
//!   Subscribe       Waiting, no name       Waiting, named
//!   Claim           Waiting, not held      Leased (fence + 1)
//!   Release         Leased                 Waiting (maybe held)
//!   LeaseExpired    Leased                 Waiting, one failure more
//!   Open            every Leased           Waiting, one failure more
//!   Unhold          held (any unsettled)   not held
//!   TornHold        every unsettled        held, reason Torn
//!   Ack             Leased                 Acked, or Owned
//!   Complete        Owned                  Acked
//!   Expire          Waiting (all of them)  Dead
//!   Exhaust         Waiting                Dead
//!   Discard         Dead                   Discarded
//!   Publish newer   Waiting (same key)     Superseded
//! ```
//!
//! A delivery that returns to `Waiting` becomes `Dead` instead if its message
//! has expired, and `Superseded` if its compact key has moved on (unless it is
//! held because records were lost: then a person decides first). A message
//! whose deliveries are all settled ends, in the same step.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use idempotency_store::{Begin, Key, Note, Op, Outcome, Retention, Table};
use mono_clock::Wait;
use record_log::Position;
use schedule_policy::{ItemId, ItemOrder, WallSecs};

use crate::fence::Lease;
use crate::record::{state_byte, state_of, Delivery, Envelope, MessageRec, Record, Summary};
use crate::types::*;

/// Test-only switches, each reintroducing one bug. They exist under
/// `cfg(test)` only, so no feature and no dependent's build can turn one on
/// (`tests/no_test_hooks.rs`). In a real build [`Switches`] holds nothing and
/// every [`flawed!`] is `false`.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Switches {
    pub split_key: bool,
    pub split_ack: bool,
    pub accept_stale: bool,
    pub salvage: bool,
    pub split_reprioritize: bool,
    pub index_from_publish: bool,
    pub snapshot_drops_hold: bool,
    /// DQ-Q13 mutant: compaction forgets the owner tag.
    pub snapshot_drops_owner: bool,
    pub snapshot_drops_priority: bool,
    pub snapshot_drops_failures: bool,
    pub snapshot_resets_fence: bool,
    pub ignore_key: bool,
    pub lapse_only_in_maintain: bool,
}

#[cfg(test)]
impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        split_key: false,
        split_ack: false,
        accept_stale: false,
        salvage: false,
        split_reprioritize: false,
        index_from_publish: false,
        snapshot_drops_hold: false,
        snapshot_drops_owner: false,
        snapshot_drops_priority: false,
        snapshot_drops_failures: false,
        snapshot_resets_fence: false,
        ignore_key: false,
        lapse_only_in_maintain: false,
    };
}

#[cfg(not(test))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Switches;

#[cfg(not(test))]
impl Switches {
    pub(crate) const SOUND: Switches = Switches;
}

/// Whether the named defect is switched on.
macro_rules! flawed {
    ($switches:expr, $name:ident) => {{
        #[cfg(test)]
        let on = $switches.$name;
        #[cfg(not(test))]
        let on = {
            let _: crate::state::Switches = $switches;
            false
        };
        on
    }};
}
pub(crate) use flawed;

/// Facts about a message that live only as long as this run.
#[derive(Clone, Default, Debug)]
pub(crate) struct Runtime {
    /// Where the record holding the payload is.
    pub at: Option<Position>,
    pub leases: BTreeMap<SubscriptionId, Lease>,
    /// Backoff: not to be offered before this.
    pub not_before: BTreeMap<SubscriptionId, Wait>,
}

/// A live message.
#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub env: Envelope,
    pub expired: bool,
    pub fences: u64,
    pub deliveries: BTreeMap<Option<SubscriptionId>, Delivery>,
    pub payload_len: usize,
    pub run: Runtime,
}

impl Message {
    pub(crate) fn order(&self) -> ItemOrder {
        ItemOrder {
            id: self.env.id,
            priority: self.env.priority,
            deadline: self.env.deadline,
            cost: self.env.cost,
        }
    }

    pub(crate) fn view(&self, incarnation: u64) -> MessageView {
        let id = |number: ItemId| MessageId {
            number: number.0,
            incarnation,
        };
        let e = &self.env;
        MessageView {
            id: id(e.id),
            topic: e.topic.clone(),
            state: MessageState::Live,
            priority: e.priority,
            deadline: e.deadline,
            cost: e.cost,
            expires: e.expires,
            expired: self.expired,
            latest: e.latest.clone(),
            replay_of: e.replay_of.as_ref().map(|r| id(r.0)),
            meta: e.meta.clone(),
            deliveries: self
                .deliveries
                .iter()
                .map(|(s, d)| DeliveryView {
                    subscription: s.clone(),
                    state: d.state,
                    failures: d.failures,
                    fence: d.fence,
                    hold: d.hold,
                })
                .collect(),
        }
    }

    /// Whether any delivery may have been made already.
    pub(crate) fn maybe_delivered(&self) -> bool {
        self.deliveries.values().any(Delivery::maybe_delivered)
    }

    /// Whether no delivery has ever been out, or may have been: only then is
    /// withdrawing it the whole truth.
    pub(crate) fn never_out(&self) -> bool {
        self.undelivered()
            && !self.maybe_delivered()
            && self.deliveries.values().all(|d| d.fence == 0)
    }

    /// Whether every delivery is still only waiting.
    pub(crate) fn undelivered(&self) -> bool {
        self.deliveries
            .values()
            .all(|d| d.state == DeliveryState::Waiting)
    }
}

impl Summary {
    pub(crate) fn view(&self, incarnation: u64) -> MessageView {
        MessageView {
            id: MessageId {
                number: self.id.0,
                incarnation,
            },
            topic: self.topic.clone(),
            state: self.state,
            priority: Default::default(),
            deadline: None,
            cost: Default::default(),
            expires: None,
            expired: false,
            latest: None,
            replay_of: None,
            meta: self.meta.clone(),
            deliveries: Vec::new(),
        }
    }
}

/// Why a record is not legal here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Illegal {
    NotFound,
    State,
    Bad,
}

/// Everything the records say.
pub(crate) struct State {
    pub messages: BTreeMap<ItemId, Message>,
    pub history: VecDeque<Summary>,
    pub subscribers: BTreeMap<TopicId, BTreeSet<SubscriptionId>>,
    /// The highest sequence seen of each compact key. Never forgotten.
    pub latest: BTreeMap<(TopicId, CompactKey), u64>,
    /// Publish keys.
    pub keys: Table,
    pub next_id: u64,
    pub epoch: u64,
    /// The program's tag, if claimed.
    pub owner: Option<Vec<u8>>,
    /// Changes at every loss, so that nothing handed out before it is obeyed.
    pub incarnation: u64,
    /// Losses nobody has acknowledged, at most one per cause, by cause.
    pub losses: Vec<Loss>,
    /// Messages changed since the queue last looked, to be reindexed.
    pub touched: BTreeSet<ItemId>,
    history_cap: usize,
    pub switches: Switches,
}

/// A publish outcome: which message, and how it ended.
pub(crate) fn outcome_of(id: ItemId, state: MessageState) -> Outcome {
    let mut bytes = id.0.to_le_bytes().to_vec();
    bytes.push(state_byte(state));
    // Nine bytes are within the limit.
    Outcome::new(&bytes).unwrap_or_else(Outcome::empty)
}

pub(crate) fn read_outcome(outcome: &Outcome) -> Option<(ItemId, MessageState)> {
    let bytes = outcome.as_bytes();
    let id = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    Some((ItemId(id), state_of(*bytes.get(8)?)?))
}

pub(crate) fn note_of(id: ItemId) -> Note {
    Note::new(&id.0.to_le_bytes()).unwrap_or_else(Note::empty)
}

const WAITING: DeliveryState = DeliveryState::Waiting;

fn fresh() -> Delivery {
    Delivery {
        state: WAITING,
        failures: 0,
        fence: 0,
        hold: None,
    }
}

/// A moved message keeps what happened to it: every new delivery starts with
/// the most attempts, the strongest hold and the latest fence of the old ones.
fn carry_history(
    old: &BTreeMap<Option<SubscriptionId>, Delivery>,
    new: &mut BTreeMap<Option<SubscriptionId>, Delivery>,
) {
    let failures = old.values().map(|d| d.failures).max().unwrap_or(0);
    let hold = old.values().filter_map(|d| d.hold).max();
    let fence = old.values().map(|d| d.fence).max().unwrap_or(0);
    for d in new.values_mut() {
        d.failures = failures;
        d.hold = hold;
        d.fence = fence;
    }
}

impl State {
    pub(crate) fn new(retention: Retention, history: u16, switches: Switches) -> Self {
        State {
            messages: BTreeMap::new(),
            history: VecDeque::new(),
            subscribers: BTreeMap::new(),
            latest: BTreeMap::new(),
            keys: Table::new(retention),
            next_id: 1,
            epoch: 0,
            owner: None,
            losses: Vec::new(),
            incarnation: 0,
            touched: BTreeSet::new(),
            history_cap: usize::from(history),
            switches,
        }
    }

    pub(crate) fn summary(&self, id: ItemId) -> Option<&Summary> {
        self.history.iter().find(|s| s.id == id)
    }

    /// The live message `id`, or why there is none.
    pub(crate) fn live(&self, id: ItemId) -> Result<&Message, Illegal> {
        self.messages
            .get(&id)
            .ok_or_else(|| match self.summary(id) {
                Some(_) => Illegal::State,
                None => Illegal::NotFound,
            })
    }

    pub(crate) fn delivery(
        &self,
        id: ItemId,
        subscription: &Option<SubscriptionId>,
    ) -> Result<&Delivery, Illegal> {
        self.live(id)?
            .deliveries
            .get(subscription)
            .ok_or(Illegal::NotFound)
    }

    /// Whether this sequence is older than the newest of its key.
    pub(crate) fn outdated(&self, topic: &TopicId, latest: &Option<(CompactKey, u64)>) -> bool {
        latest.as_ref().is_some_and(|(key, sequence)| {
            self.latest
                .get(&(topic.clone(), key.clone()))
                .is_some_and(|highest| sequence < highest)
        })
    }

    pub(crate) fn subscribed(&self, topic: &TopicId, subscription: &SubscriptionId) -> bool {
        self.subscribers
            .get(topic)
            .is_some_and(|s| s.contains(subscription))
    }

    /// Whether `record` may be applied now.
    pub(crate) fn check(&self, record: &Record) -> Result<(), Illegal> {
        let need = |fine: bool| match fine {
            true => Ok(()),
            false => Err(Illegal::Bad),
        };
        let delivery = |id: ItemId, s: &SubscriptionId, fine: &dyn Fn(DeliveryState) -> bool| {
            let d = self.delivery(id, &Some(s.clone()))?;
            match fine(d.state) {
                true => Ok(()),
                false => Err(Illegal::State),
            }
        };
        let leased = |state| state == DeliveryState::Leased;
        match record {
            Record::Open {
                epoch, incarnation, ..
            } => {
                // Only a loss changes it, and that is written as a snapshot.
                let same = self.incarnation == 0 || self.incarnation == *incarnation;
                need(*epoch > self.epoch && *incarnation != 0 && same)
            }
            Record::Publish { env, .. } => {
                if let Some((old, subscription)) = &env.replay_of {
                    match self.delivery(*old, subscription)?.state {
                        DeliveryState::Dead { .. } => {}
                        _ => return Err(Illegal::State),
                    }
                }
                need(
                    env.id.0 == self.next_id
                        && !self.keys.contains(&env.key)
                        && !self.outdated(&env.topic, &env.latest),
                )
            }
            Record::Subscribe {
                topic,
                subscription,
            }
            | Record::Subscriber {
                topic,
                subscription,
            } => need(!self.subscribed(topic, subscription)),
            Record::Claim {
                id,
                subscription,
                fence,
            } => {
                delivery(*id, subscription, &|s| s == WAITING)?;
                need(
                    self.delivery(*id, &Some(subscription.clone()))?
                        .hold
                        .is_none(),
                )?;
                need(Some(*fence) == self.live(*id)?.fences.checked_add(1))
            }
            Record::Release {
                id, subscription, ..
            }
            | Record::Ack {
                id, subscription, ..
            }
            | Record::LeaseExpired {
                id, subscription, ..
            } => delivery(*id, subscription, &leased),
            Record::Unhold { id, subscription } => {
                let d = self.delivery(*id, &Some(subscription.clone()))?;
                match d.hold.is_some() && !d.state.is_settled() {
                    true => Ok(()),
                    false => Err(Illegal::State),
                }
            }
            Record::LossesSeen => Ok(()),
            Record::Complete {
                id, subscription, ..
            } => delivery(*id, subscription, &|s| s == DeliveryState::Owned),
            Record::Exhaust {
                id, subscription, ..
            } => delivery(*id, subscription, &|s| s == WAITING),
            Record::Cancel { id, .. } => match self.live(*id)?.never_out() {
                true => Ok(()),
                false => Err(Illegal::State),
            },
            Record::Reprioritize { id, .. } => {
                let m = self.live(*id)?;
                match m
                    .deliveries
                    .values()
                    .any(|d| d.state == DeliveryState::Leased)
                {
                    true => Err(Illegal::State),
                    false => Ok(()),
                }
            }
            Record::Transfer { id, topic, .. } => {
                let m = self.live(*id)?;
                // A transfer makes fresh deliveries, which would lose a
                // hold that says a message may already have been delivered.
                let free = m.undelivered() && !m.maybe_delivered();
                match free && !self.outdated(topic, &m.env.latest) {
                    true => need(m.env.topic != *topic),
                    false => Err(Illegal::State),
                }
            }
            Record::Expire { id, .. } => {
                let m = self.live(*id)?;
                need(!m.expired && m.env.expires.is_some())
            }
            Record::Discard {
                id, subscription, ..
            } => match self.delivery(*id, subscription)?.state {
                DeliveryState::Dead { .. } => Ok(()),
                _ => Err(Illegal::State),
            },
            Record::ExpireKey { key } => {
                need(self.keys.check(&Op::Expire { key: key.clone() }).is_ok())
            }
            Record::Message(m) => need(
                m.env.id.0 < self.next_id
                    && !self.messages.contains_key(&m.env.id)
                    && !m.deliveries.is_empty(),
            ),
            Record::Meta { .. } => need(self.messages.is_empty() && self.history.is_empty()),
            Record::Key { op } => {
                let key = match op {
                    Op::Begin { key, .. } | Op::Complete { key, .. } => key,
                    // The queue's table takes no commits and no holds.
                    Op::Abandon { .. }
                    | Op::Expire { .. }
                    | Op::Commit { .. }
                    | Op::Hold { .. } => return Err(Illegal::Bad),
                };
                need(!self.keys.contains(key))
            }
            Record::History(s) => need(s.state.is_terminal() && s.id.0 < self.next_id),
            Record::Latest { topic, key, .. } => {
                need(!self.latest.contains_key(&(topic.clone(), key.clone())))
            }
        }
    }

    /// Applies `record`, or changes nothing. `at` is where it was stored.
    pub(crate) fn apply(&mut self, record: Record, at: Position) -> Result<(), Illegal> {
        self.check(&record)?;
        match record {
            Record::Open {
                epoch,
                at: when,
                incarnation,
            } => {
                self.epoch = epoch;
                self.incarnation = incarnation;
                let leased: Vec<(ItemId, Option<SubscriptionId>)> = self
                    .messages
                    .values()
                    .flat_map(|m| {
                        m.deliveries
                            .iter()
                            .filter(|(_, d)| d.state == DeliveryState::Leased)
                            .map(|(s, _)| (m.env.id, s.clone()))
                    })
                    .collect();
                // The process that held these stopped without answering.
                // Those whose topic redelivers were given back already.
                for (id, subscription) in leased {
                    let hold = Some(HoldReason::Lapsed);
                    self.give_back(id, &subscription, true, hold, when)?;
                }
            }
            Record::Publish {
                env,
                at: when,
                payload,
            } => {
                if !flawed!(self.switches, split_key) {
                    let begin = Op::Begin {
                        key: env.key.clone(),
                        fp: env.fp,
                        note: note_of(env.id),
                    };
                    self.keys.replay(&begin).map_err(|_| Illegal::Bad)?;
                }
                self.next_id += 1;
                self.advance(&env.topic, &env.latest, when)?;
                let replayed = env.replay_of.clone();
                let id = env.id;
                let deliveries = self.fan_out(&env.topic);
                self.messages.insert(
                    id,
                    Message {
                        env,
                        expired: false,
                        fences: 0,
                        deliveries,
                        payload_len: payload.len(),
                        run: Runtime {
                            at: Some(at),
                            ..Runtime::default()
                        },
                    },
                );
                self.touched.insert(id);
                if let Some((old, subscription)) = replayed {
                    self.set(old, &subscription, DeliveryState::Discarded);
                    self.settle(old, when)?;
                }
            }
            Record::Subscribe {
                topic,
                subscription,
            } => {
                for m in self.messages.values_mut() {
                    if m.env.topic != topic {
                        continue;
                    }
                    let unnamed = m.deliveries.get(&None);
                    if unnamed.is_some_and(|d| d.state == WAITING) {
                        if let Some(d) = m.deliveries.remove(&None) {
                            m.deliveries.insert(Some(subscription.clone()), d);
                            self.touched.insert(m.env.id);
                        }
                    }
                }
                self.subscribers
                    .entry(topic)
                    .or_default()
                    .insert(subscription);
            }
            Record::Subscriber {
                topic,
                subscription,
            } => {
                self.subscribers
                    .entry(topic)
                    .or_default()
                    .insert(subscription);
            }
            Record::Claim {
                id,
                subscription,
                fence,
            } => {
                self.change_message(id, |m| m.fences = fence);
                self.change_delivery(id, &Some(subscription), |d| {
                    d.state = DeliveryState::Leased;
                    d.fence = fence;
                });
            }
            Record::Release {
                id,
                subscription,
                hold,
                at: when,
            } => self.give_back(id, &Some(subscription), false, hold, when)?,
            Record::LeaseExpired {
                id,
                subscription,
                hold,
                at: when,
            } => {
                let hold = hold.then_some(HoldReason::Lapsed);
                self.give_back(id, &Some(subscription), true, hold, when)?;
            }
            Record::Unhold { id, subscription } => {
                let slot = Some(subscription);
                let outdated = {
                    let m = self.live(id)?;
                    self.outdated(&m.env.topic, &m.env.latest)
                };
                self.change_delivery(id, &slot, |d| {
                    d.hold = None;
                    // It was held past a newer sequence of its key.
                    if outdated && d.state == WAITING {
                        d.state = DeliveryState::Superseded;
                    }
                });
                // `Record::Unhold` carries no time; the key's age does not matter.
                self.settle(id, None)?;
            }
            Record::LossesSeen => self.losses.clear(),
            Record::Ack {
                id,
                subscription,
                hold_key,
                at: when,
            } => {
                let state = match hold_key {
                    true => DeliveryState::Owned,
                    false => DeliveryState::Acked,
                };
                self.set(id, &Some(subscription), state);
                self.settle(id, when)?;
            }
            Record::Complete {
                id,
                subscription,
                at: when,
            } => {
                self.set(id, &Some(subscription), DeliveryState::Acked);
                self.settle(id, when)?;
            }
            Record::Cancel { id, at: when } => {
                self.finish(id, MessageState::Cancelled, when)?;
            }
            Record::Reprioritize {
                id,
                priority,
                deadline,
            } => {
                self.change_message(id, |m| {
                    m.env.priority = priority;
                    m.env.deadline = deadline;
                });
            }
            Record::Transfer {
                id,
                topic,
                at: when,
            } => {
                let latest = self.live(id)?.env.latest.clone();
                self.advance(&topic, &latest, when)?;
                let mut deliveries = self.fan_out(&topic);
                carry_history(&self.live(id)?.deliveries, &mut deliveries);
                self.change_message(id, |m| {
                    m.env.topic = topic;
                    m.deliveries = deliveries;
                    m.run.not_before.clear();
                });
            }
            Record::Expire { id, at: when } => {
                self.change_message(id, |m| {
                    m.expired = true;
                    for d in m.deliveries.values_mut() {
                        if d.state == WAITING {
                            d.state = DeliveryState::Dead {
                                reason: DeadReason::Expired,
                                at: when.map(WallSecs),
                            };
                            d.drop_stale_backoff();
                        }
                    }
                });
            }
            Record::Exhaust {
                id,
                subscription,
                at: when,
            } => self.set(
                id,
                &Some(subscription),
                DeliveryState::Dead {
                    reason: DeadReason::TooManyAttempts,
                    at: when.map(WallSecs),
                },
            ),
            Record::Discard {
                id,
                subscription,
                at: when,
            } => {
                self.set(id, &subscription, DeliveryState::Discarded);
                self.settle(id, when)?;
            }
            Record::ExpireKey { key } => {
                self.keys
                    .replay(&Op::Expire { key })
                    .map_err(|_| Illegal::Bad)?;
            }
            Record::Message(MessageRec {
                env,
                expired,
                fences,
                deliveries,
                payload,
            }) => {
                self.touched.insert(env.id);
                self.messages.insert(
                    env.id,
                    Message {
                        env,
                        expired,
                        fences,
                        deliveries: deliveries.into_iter().collect(),
                        payload_len: payload.len(),
                        run: Runtime {
                            at: Some(at),
                            ..Runtime::default()
                        },
                    },
                );
            }
            Record::Meta {
                next_id,
                epoch,
                incarnation,
                owner,
                losses,
            } => {
                self.incarnation = incarnation;
                self.losses = losses;
                self.next_id = next_id;
                self.epoch = epoch;
                self.owner = owner;
            }
            Record::Key { op } => {
                self.keys.replay(&op).map_err(|_| Illegal::Bad)?;
            }
            Record::History(s) => self.remember(s),
            Record::Latest {
                topic,
                key,
                sequence,
            } => {
                self.latest.insert((topic, key), sequence);
            }
        }
        Ok(())
    }

    /// Every live message must hold its publish key: the two are written in
    /// one record, so anything else is damage.
    pub(crate) fn consistent(&self) -> bool {
        self.messages.values().all(|m| {
            self.keys.decide(&m.env.key, &m.env.fp) == Begin::InProgress(note_of(m.env.id))
        })
    }

    /// A delivery for each subscription of `topic`, or one with no name.
    fn fan_out(&self, topic: &TopicId) -> BTreeMap<Option<SubscriptionId>, Delivery> {
        match self.subscribers.get(topic) {
            Some(names) => names.iter().map(|s| (Some(s.clone()), fresh())).collect(),
            None => [(None, fresh())].into_iter().collect(),
        }
    }

    /// Latest wins: records the new highest sequence and supersedes what was
    /// still only waiting with a lower one.
    fn advance(
        &mut self,
        topic: &TopicId,
        latest: &Option<(CompactKey, u64)>,
        when: Option<u64>,
    ) -> Result<(), Illegal> {
        let Some((key, sequence)) = latest else {
            return Ok(());
        };
        self.latest.insert((topic.clone(), key.clone()), *sequence);
        let older: Vec<ItemId> = self
            .messages
            .values()
            .filter(|m| {
                m.env.topic == *topic
                    && m.env
                        .latest
                        .as_ref()
                        .is_some_and(|(k, s)| k == key && s < sequence)
            })
            .map(|m| m.env.id)
            .collect();
        for id in older {
            self.change_message(id, |m| {
                for d in m.deliveries.values_mut() {
                    // One that may have been delivered already stays in
                    // sight until a person resolves it.
                    if d.state == WAITING && !d.maybe_delivered() {
                        d.state = DeliveryState::Superseded;
                        d.drop_stale_backoff();
                    }
                }
            });
            self.settle(id, when)?;
        }
        Ok(())
    }

    /// A lease ends without an acknowledgement.
    fn give_back(
        &mut self,
        id: ItemId,
        subscription: &Option<SubscriptionId>,
        failed: bool,
        hold: Option<HoldReason>,
        when: Option<u64>,
    ) -> Result<(), Illegal> {
        let outdated = {
            let m = self.live(id)?;
            self.outdated(&m.env.topic, &m.env.latest)
        };
        let expired = self.live(id)?.expired;
        self.change_delivery(id, subscription, |d| {
            if failed {
                d.failures = d.failures.saturating_add(1);
            }
            d.hold = d.hold.max(hold);
            d.state = if expired {
                DeliveryState::Dead {
                    reason: DeadReason::Expired,
                    at: when.map(WallSecs),
                }
            } else if outdated && !d.maybe_delivered() {
                DeliveryState::Superseded
            } else {
                DeliveryState::Waiting
            };
            d.drop_stale_backoff();
        });
        self.settle(id, when)
    }

    /// The log lost records: holds every unsettled delivery and remembers
    /// the loss. A hold is never replaced by a weaker one.
    pub(crate) fn record_loss(&mut self, loss: Loss) {
        for (id, m) in &mut self.messages {
            for d in m.deliveries.values_mut() {
                if !d.state.is_settled() {
                    d.hold = d.hold.max(Some(loss.cause));
                    self.touched.insert(*id);
                }
            }
        }
        match self.losses.binary_search_by_key(&loss.cause, |l| l.cause) {
            Ok(at) => {
                let old = &mut self.losses[at];
                old.discarded_bytes = old.discarded_bytes.saturating_add(loss.discarded_bytes);
                old.epoch = loss.epoch;
            }
            Err(at) => self.losses.insert(at, loss),
        }
    }

    /// After a loss only. A damaged snapshot may keep messages and lose their
    /// publish keys (the key records come last), so each surviving message
    /// takes its key again, and a key waiting for a message that is gone is
    /// dropped.
    pub(crate) fn rebuild_keys(&mut self) {
        let orphans: Vec<Key> = self
            .keys
            .snapshot_ops()
            .filter_map(|op| match op {
                Op::Begin { key, note, .. } => {
                    let owned = self
                        .messages
                        .values()
                        .any(|m| m.env.key == key && note == note_of(m.env.id));
                    (!owned).then_some(key)
                }
                _ => None,
            })
            .collect();
        for key in orphans {
            // The key was just listed as in progress, so this cannot fail.
            let _ = self.keys.replay(&Op::Abandon { key });
        }
        for m in self.messages.values() {
            let (key, fp, note) = (&m.env.key, m.env.fp, note_of(m.env.id));
            if self.keys.decide(key, &fp) != Begin::InProgress(note) {
                let begin = Op::Begin {
                    key: key.clone(),
                    fp,
                    note: note_of(m.env.id),
                };
                // Refused only for a key already taken; `consistent` then
                // refuses the log.
                let _ = self.keys.replay(&begin);
            }
        }
    }

    /// Changes a live message and marks it for reindexing. Every caller has
    /// had the record checked, so the message is there.
    fn change_message(&mut self, id: ItemId, change: impl FnOnce(&mut Message)) {
        if let Some(m) = self.messages.get_mut(&id) {
            change(m);
        }
        self.touched.insert(id);
    }

    /// The same for one delivery of it.
    fn change_delivery(
        &mut self,
        id: ItemId,
        subscription: &Option<SubscriptionId>,
        change: impl FnOnce(&mut Delivery),
    ) {
        self.change_message(id, |m| {
            if let Some(d) = m.deliveries.get_mut(subscription) {
                change(d);
            }
        });
    }

    fn set(&mut self, id: ItemId, subscription: &Option<SubscriptionId>, state: DeliveryState) {
        self.change_delivery(id, subscription, |d| {
            d.state = state;
            d.drop_stale_backoff();
        });
    }

    /// Ends the message if every delivery is settled.
    fn settle(&mut self, id: ItemId, when: Option<u64>) -> Result<(), Illegal> {
        let Some(m) = self.messages.get(&id) else {
            return Ok(());
        };
        if !m.deliveries.values().all(|d| d.state.is_settled()) {
            return Ok(());
        }
        let any = |state| m.deliveries.values().any(|d| d.state == state);
        let end = if any(DeliveryState::Acked) {
            MessageState::Acked
        } else if any(DeliveryState::Discarded) {
            MessageState::Discarded
        } else {
            MessageState::Superseded
        };
        self.finish(id, end, when)
    }

    /// Ends a message and completes its publish key in the same step.
    fn finish(
        &mut self,
        id: ItemId,
        state: MessageState,
        when: Option<u64>,
    ) -> Result<(), Illegal> {
        let m = self.messages.remove(&id).ok_or(Illegal::NotFound)?;
        self.touched.insert(id);
        let done = Op::Complete {
            key: m.env.key,
            fp: m.env.fp,
            outcome: outcome_of(id, state),
            at: when,
        };
        self.keys.replay(&done).map_err(|_| Illegal::Bad)?;
        let acked = m
            .deliveries
            .into_iter()
            .filter(|(_, d)| d.state == DeliveryState::Acked)
            .map(|(s, d)| (s, d.fence))
            .collect();
        self.remember(Summary {
            id,
            topic: m.env.topic,
            state,
            acked,
            meta: m.env.meta,
        });
        Ok(())
    }

    fn remember(&mut self, summary: Summary) {
        self.history.push_back(summary);
        while self.history.len() > self.history_cap {
            self.history.pop_front();
        }
    }
}
