//! The queue: the state machine, made durable.
//!
//! Every method has the same shape, and it is the whole design:
//!
//! ```text
//!   1. validate (nothing changes if this fails)
//!   2. append ONE record to the log, which syncs
//!   3. apply that record to the state in memory
//!   4. answer
//! ```
//!
//! A crash before step 2 completes changes nothing anyone was told about. A
//! crash after it is repaired by replay. If step 2 *fails*, the record may or
//! may not be on the medium, so the queue is **poisoned** and every later
//! change is refused until it is reopened: the reopened state is the truth.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use idempotency_store::{Begin, Fingerprint, Key, Op};
use mono_clock::Ticks;
use record_log::{
    Entry, Geometry, Log, LogError, LogLimits, LogMedium, LogSource, Position, RecordReader,
    RecordSource, RecordStore, Recovery, SnapshotSource, Tail,
};
use schedule_policy::{Filter, ItemId, Pick, Priority, ReadyIndex, WallSecs};

use crate::fence::{self, Lease};
use crate::record::{
    decode, worst_history, worst_message, DecodeError, Delivery, Envelope, MessageRec, Record,
    MAX_OWNER, WORST_KEY, WORST_LATEST, WORST_SUBSCRIBER,
};
use crate::space::Packer;
use crate::state::{flawed, note_of, read_outcome, Illegal, Message, State, Switches};
use crate::types::*;

/// Ids above this are not given out (the ready index refuses them).
const MAX_ID: u64 = 1 << 62;

/// One subscription of one topic has its own ready index.
type Queueing = (TopicId, SubscriptionId);

/// A durable publish/subscribe queue. See the crate documentation.
///
/// `S` is the log it keeps its records in: [`record_log::Log`] on a medium, or
/// anything else that implements [`RecordStore`].
pub struct Queue<S: RecordStore> {
    log: S,
    geometry: Geometry,
    reserve: u16,
    config: QueueConfig,
    policies: Box<dyn TopicPolicies>,
    time: Box<dyn TimeSource>,
    pub(crate) state: State,
    indexes: BTreeMap<Queueing, ReadyIndex>,
    /// Which indexes hold each message.
    indexed: BTreeMap<ItemId, Vec<Queueing>>,
    /// The latest wall time seen: it never goes backwards within a run.
    high_water: WallSecs,
    poisoned: bool,
}

type Result<T, S> = core::result::Result<T, QueueError<<S as RecordStore>::Error>>;

fn refusal<E>(illegal: Illegal) -> QueueError<E> {
    match illegal {
        Illegal::NotFound => QueueError::NotFound,
        Illegal::State => QueueError::NotAllowed,
        Illegal::Bad => QueueError::BadRecord,
    }
}

/// A value that is neither the current incarnation nor the first one. A source
/// that keeps offering those is not random, and nothing is accepted from it.
fn new_incarnation(nonces: &mut dyn NonceSource, current: u64) -> Option<u64> {
    (0..4)
        .filter_map(|_| nonces.nonce())
        .find(|&n| n != 0 && n != current)
}

/// Whether recovery says records are gone.
fn queue_lost(recovery: &Recovery) -> bool {
    recovery.tail == Tail::Torn || recovery.salvaged
}

/// A position this queue recorded that no longer holds a record is damage,
/// not a caller's mistake.
fn damage<E>(error: LogError<E>) -> QueueError<E> {
    match error {
        LogError::BadPosition => QueueError::BadRecord,
        other => QueueError::Log(other),
    }
}

/// How long to wait after `failures` leases ended unacknowledged.
fn backoff(base: core::time::Duration, failures: u8) -> core::time::Duration {
    base.saturating_mul(1 << u32::from(failures.saturating_sub(1).min(6)))
}

/// What `open` answers.
type Opened<S> = core::result::Result<(Queue<S>, Reopened), QueueError<<S as RecordStore>::Error>>;

impl<M: LogMedium> Queue<Log<M>> {
    /// Recovers the queue from `medium` and starts a new epoch: every lease of
    /// before is over and counts as a failed attempt; see
    /// [`LapsePolicy`] for whether it is offered again.
    pub fn open(
        medium: M,
        log: LogLimits,
        config: QueueConfig,
        policies: Box<dyn TopicPolicies>,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
    ) -> Opened<Log<M>> {
        Self::open_with(medium, log, config, policies, time, nonces, Switches::SOUND)
    }

    pub(crate) fn open_with(
        medium: M,
        limits: LogLimits,
        config: QueueConfig,
        policies: Box<dyn TopicPolicies>,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
        switches: Switches,
    ) -> Opened<Log<M>> {
        #[cfg(test)]
        if switches.salvage {
            let source = Salvaging { medium, limits };
            return Queue::recover(source, config, policies, time, nonces, switches);
        }
        let source = LogSource { medium, limits };
        Queue::recover(source, config, policies, time, nonces, switches)
    }
}

impl<S: RecordStore> Queue<S> {
    /// [`open`](Queue::open) over any [`RecordSource`].
    pub fn open_on<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        config: QueueConfig,
        policies: Box<dyn TopicPolicies>,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
    ) -> Opened<S> {
        Self::recover(source, config, policies, time, nonces, Switches::SOUND)
    }

    /// The space rules of [`open`](Self::open), in one place.
    fn configured(geometry: Geometry, limits: LogLimits, config: &QueueConfig) -> bool {
        let meta = usize::from(config.max_meta);
        let subs = usize::from(config.max_subscriptions);
        let largest = worst_message(Key::MAX, meta, subs, config.max_payload as usize)
            .max(worst_history(meta, subs))
            .max(WORST_KEY)
            .max(WORST_LATEST)
            .max(WORST_SUBSCRIBER);
        let static_part = Packer::new(geometry).finish(config);
        limits.max_record as usize >= largest
            && limits.reserve_segments >= 1
            && u32::from(geometry.segments) > 2 * u32::from(limits.reserve_segments)
            && static_part <= u64::from(limits.reserve_segments)
            && config.max_subscriptions >= 1
    }

    fn recover<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        config: QueueConfig,
        policies: Box<dyn TopicPolicies>,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
        switches: Switches,
    ) -> Opened<S> {
        let geometry = source.geometry();
        let limits = source.limits();
        if !Self::configured(geometry, limits, &config) {
            return Err(QueueError::BadConfig);
        }
        let mut state = State::new(config.retention, config.history, switches);
        let mut failure = None;
        // Only the `index_from_publish` mutant uses this.
        let mut published = Vec::new();
        let mut visit = |at: Position, entry: Entry<'_>| {
            if failure.is_some() {
                return;
            }
            let (bytes, in_snapshot) = match entry {
                Entry::Snapshot(bytes) => (bytes, true),
                Entry::Record(bytes) => (bytes, false),
            };
            let record = match decode(bytes) {
                Ok(record) => record,
                Err(DecodeError::Unknown) => return failure = Some(QueueError::UnknownRecord),
                Err(DecodeError::Bad) => return failure = Some(QueueError::BadRecord),
            };
            let placed_well = record.is_snapshot() == in_snapshot
                || (flawed!(switches, split_key) && matches!(record, Record::Key { .. }));
            if flawed!(switches, index_from_publish) {
                if let Record::Publish { env, .. } = &record {
                    published.push((env.id, env.priority));
                }
            }
            if !placed_well || state.apply(record, at).is_err() {
                failure = Some(QueueError::BadRecord);
            }
        };
        let (log, recovery) = source.replay(&mut visit).map_err(QueueError::Log)?;
        if let Some(e) = failure {
            return Err(e);
        }
        // A torn tail or a salvage means records are gone.
        let lost = queue_lost(&recovery);
        if lost {
            state.rebuild_keys();
        }
        if !state.consistent() {
            return Err(QueueError::BadRecord);
        }
        let mut queue = Queue {
            log,
            geometry,
            reserve: limits.reserve_segments,
            config,
            policies,
            time,
            state,
            indexes: BTreeMap::new(),
            indexed: BTreeMap::new(),
            high_water: WallSecs(0),
            poisoned: false,
        };
        let returned: Vec<(ItemId, SubscriptionId)> = queue
            .state
            .messages
            .values()
            .flat_map(|m| {
                m.deliveries
                    .iter()
                    .filter(|(_, d)| d.state == DeliveryState::Leased)
                    .filter_map(|(s, _)| Some((m.env.id, s.clone()?)))
            })
            .collect();
        // Settings come from outside the log, so a mistake in them must be
        // caught before anything is written: a topic whose settings could not
        // have accepted the messages it holds is refused, not "applied" by
        // dead-lettering them.
        queue.check_topics()?;
        // Every queue gets its own incarnation when it is made, and a new one
        // at every loss: an id or token never names a message of another
        // medium, or of another past of this one. No nonce, no queue.
        if lost || queue.state.incarnation == 0 {
            queue.state.incarnation =
                new_incarnation(nonces, queue.state.incarnation).ok_or(QueueError::NoNonce)?;
        }
        // What looks unsettled may have been delivered or withdrawn, so it is
        // held, and the loss remembered.
        if lost {
            let cause = match recovery.salvaged {
                true => HoldReason::Salvaged,
                false => HoldReason::Torn,
            };
            queue.state.record_loss(Loss {
                cause,
                discarded_bytes: recovery.discarded_bytes,
                epoch: queue.state.epoch.saturating_add(1),
            });
            // Indexed below, with everything else.
            queue.state.touched.clear();
        }
        // The empty-queue rules above say nothing about what is held. A queue
        // that could not compact would fail later, part way through a change.
        if !queue.snapshot_fits(None) {
            return Err(QueueError::NoRoom);
        }
        // The log stops reporting a loss once something is written to it, so
        // the first thing written must carry the loss: a compaction, which is
        // all or nothing. It also proves the space is really there, which
        // after a salvage no arithmetic here can.
        if lost {
            queue.compact_now().map_err(|e| match e {
                QueueError::Log(LogError::Full) => QueueError::NoRoom,
                other => other,
            })?;
        }
        let epoch = queue.state.epoch.checked_add(1).ok_or(QueueError::Full)?;
        let at = queue.time.wall().map(|w| w.0);
        // Leases of a topic that redelivers come back unheld; `Open` holds
        // every other one.
        for (id, subscription) in &returned {
            let m = queue.state.live(*id).map_err(refusal)?;
            if queue.policies.settings(&m.env.topic).lapse == LapsePolicy::Redeliver {
                queue.commit(Record::LeaseExpired {
                    id: *id,
                    subscription: subscription.clone(),
                    hold: false,
                    at,
                })?;
            }
        }
        let incarnation = queue.state.incarnation;
        queue.commit(Record::Open {
            epoch,
            at,
            incarnation,
        })?;
        // Backoff is counted on a monotonic clock, so it starts again.
        let mono = queue.time.mono();
        let ids: Vec<ItemId> = queue.state.messages.keys().copied().collect();
        for id in ids {
            let Some(m) = queue.state.messages.get_mut(&id) else {
                continue;
            };
            let base = queue.policies.settings(&m.env.topic).backoff;
            for (subscription, d) in &m.deliveries {
                if let (Some(s), true) = (subscription, d.failures > 0) {
                    let until = fence::deadline(mono, backoff(base, d.failures));
                    m.run.not_before.insert(s.clone(), until);
                }
            }
            queue.reindex(id)?;
        }
        queue.exhaust_due(&mut Vec::new())?;
        if flawed!(switches, index_from_publish) {
            // The mutant: the index keeps the priority first published.
            let now = queue.now();
            for (id, priority) in published {
                let Some(m) = queue.state.messages.get(&id) else {
                    continue;
                };
                let mut order = m.order();
                order.priority = priority;
                for key in queue.indexed.get(&id).into_iter().flatten() {
                    if let Some(index) = queue.indexes.get_mut(key) {
                        let _ = index.update(order, now);
                    }
                }
            }
        }
        let returned = returned
            .into_iter()
            .map(|(id, s)| (queue.id(id), s))
            .collect();
        Ok((queue, Reopened { returned, recovery }))
    }

    // ── Plumbing ────────────────────────────────────────────────────────────

    /// The public id of a message of this incarnation.
    fn id(&self, number: ItemId) -> MessageId {
        MessageId {
            number: number.0,
            incarnation: self.state.incarnation,
        }
    }

    /// The message a caller's id names, if the id is of this incarnation.
    fn number(&self, id: MessageId) -> Result<ItemId, S> {
        match id.incarnation == self.state.incarnation {
            true => Ok(ItemId(id.number)),
            false => Err(QueueError::StaleIncarnation),
        }
    }

    fn usable(&self) -> Result<(), S> {
        match self.poisoned {
            true => Err(QueueError::Log(LogError::Poisoned)),
            false => Ok(()),
        }
    }

    /// The wall time for ordering: never earlier than any seen before.
    fn now(&mut self) -> WallSecs {
        if let Some(wall) = self.time.wall() {
            self.high_water = self.high_water.max(wall);
        }
        self.high_water
    }

    /// Start of every changing method.
    fn enter(&mut self) -> Result<WallSecs, S> {
        self.usable()?;
        Ok(self.now())
    }

    fn wall_secs(&mut self) -> Option<u64> {
        self.time.wall().map(|w| w.0)
    }

    /// Appends one record (compacting first if the log is full), applies it
    /// and reindexes what it touched.
    fn commit(&mut self, record: Record) -> Result<(), S> {
        self.usable()?;
        let bytes = record.encode();
        let mut result = self.log.append(&bytes);
        if matches!(result, Err(LogError::Full)) {
            // Nothing was written; make room and try once more.
            self.compact_now()?;
            result = self.log.append(&bytes);
        }
        let at = match result {
            Ok(at) => at,
            Err(e) => {
                self.poisoned = true;
                return Err(QueueError::Log(e));
            }
        };
        // The record was checked before it was written.
        self.state.apply(record, at).map_err(|_| {
            self.poisoned = true;
            QueueError::BadRecord
        })?;
        // Indexing calls the injected ordering policy. Should it panic, the
        // index is left half built, so the queue stays poisoned: a message
        // must never go quietly missing from it.
        self.poisoned = true;
        let indexed = core::mem::take(&mut self.state.touched)
            .into_iter()
            .try_for_each(|id| self.reindex(id));
        self.poisoned = false;
        indexed
    }

    /// Checks, then commits.
    fn transition(&mut self, record: Record) -> Result<(), S> {
        self.state.check(&record).map_err(refusal)?;
        self.commit(record)
    }

    /// Makes the ready indexes agree with the message: in exactly the indexes
    /// of its waiting deliveries that may still be tried.
    fn reindex(&mut self, id: ItemId) -> Result<(), S> {
        for key in self.indexed.remove(&id).unwrap_or_default() {
            if let Some(index) = self.indexes.get_mut(&key) {
                index.remove(id);
                if index.is_empty() {
                    self.indexes.remove(&key);
                }
            }
        }
        let Some(m) = self.state.messages.get(&id) else {
            return Ok(());
        };
        let (topic, order) = (m.env.topic.clone(), m.order());
        let settings = self.policies.settings(&topic);
        let waiting: Vec<SubscriptionId> = m
            .deliveries
            .iter()
            .filter(|(_, d)| {
                d.state == DeliveryState::Waiting
                    && d.hold.is_none()
                    && (d.failures < settings.max_attempts || settings.max_attempts == 0)
            })
            .filter_map(|(s, _)| s.clone())
            .collect();
        let now = self.high_water;
        for subscription in waiting {
            let key = (topic.clone(), subscription);
            if !self.indexes.contains_key(&key) {
                let index = ReadyIndex::new(self.policies.policy(&topic), settings.index.clone())
                    .map_err(|_| QueueError::BadConfig)?;
                self.indexes.insert(key.clone(), index);
            }
            if let Some(index) = self.indexes.get_mut(&key) {
                // Cannot fail unless the capacity was lowered between runs.
                index
                    .insert(order, now)
                    .map_err(|_| QueueError::BadConfig)?;
                self.indexed.entry(id).or_default().push(key);
            }
        }
        Ok(())
    }

    /// The topic can be configured, and takes one more message.
    fn topic_has_room(&mut self, topic: &TopicId) -> Result<(), S> {
        let live = self
            .state
            .messages
            .values()
            .filter(|m| m.env.topic == *topic)
            .count();
        let settings = self.policies.settings(topic);
        if live >= settings.index.capacity as usize {
            return Err(QueueError::Full);
        }
        self.configurable(topic)
    }

    /// A bad configuration must be refused before anything is durable.
    fn configurable(&mut self, topic: &TopicId) -> Result<(), S> {
        let settings = self.policies.settings(topic);
        if settings.max_attempts == 0 {
            return Err(QueueError::BadConfig);
        }
        ReadyIndex::new(self.policies.policy(topic), settings.index)
            .map(|_| ())
            .map_err(|_| QueueError::BadConfig)
    }

    /// Every topic that holds messages must have usable settings with room
    /// for all of them.
    fn check_topics(&mut self) -> Result<(), S> {
        let mut live: BTreeMap<TopicId, usize> = BTreeMap::new();
        for m in self.state.messages.values() {
            *live.entry(m.env.topic.clone()).or_default() += 1;
        }
        for (topic, held) in live {
            self.configurable(&topic)?;
            if held > self.policies.settings(&topic).index.capacity as usize {
                return Err(QueueError::BadConfig);
            }
        }
        Ok(())
    }

    /// Whether the snapshot of what is held now, with one more message
    /// (`key`, `meta` and `payload` lengths) if given, fits the reserve.
    ///
    /// Every limit is taken as the larger of the configuration and what the
    /// log really holds: a configuration may have been lowered since.
    fn snapshot_fits(&self, more: Option<(usize, usize, usize)>) -> bool {
        let state = &self.state;
        let mut config = self.config;
        let most = |limit: u16, held: usize| limit.max(u16::try_from(held).unwrap_or(u16::MAX));
        let deliveries = state.messages.values().map(|m| m.deliveries.len()).max();
        let names = state.subscribers.values().map(BTreeSet::len).max();
        let actual = u8::try_from(deliveries.max(names).unwrap_or(0)).unwrap_or(u8::MAX);
        config.max_subscriptions = config.max_subscriptions.max(actual);
        config.max_topics = most(config.max_topics, state.subscribers.len());
        let metas = state
            .messages
            .values()
            .map(|m| m.env.meta.len())
            .chain(state.history.iter().map(|s| s.meta.len()));
        config.max_meta = most(config.max_meta, metas.max().unwrap_or(0));
        let held = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        config.max_compact_keys = config.max_compact_keys.max(held(state.latest.len()));
        config.retention.max_entries = config.retention.max_entries.max(held(state.keys.len()));
        let subs = usize::from(config.max_subscriptions);
        let mut packer = Packer::new(self.geometry);
        for m in state.messages.values() {
            let e = &m.env;
            packer.add(worst_message(
                e.key.as_bytes().len(),
                e.meta.len(),
                subs,
                m.payload_len,
            ));
        }
        if let Some((key, meta, payload)) = more {
            packer.add(worst_message(key, meta, subs, payload));
        }
        packer.finish(&config) <= u64::from(self.reserve)
    }

    // ── Ids ─────────────────────────────────────────────────────────────────

    /// The [`MessageId::incarnation`] of every id this queue hands out now.
    pub fn incarnation(&self) -> u64 {
        self.state.incarnation
    }

    // ── Losses ──────────────────────────────────────────────────────────────

    /// What the log has lost and nobody has acknowledged yet.
    pub fn losses(&self) -> impl Iterator<Item = Loss> + '_ {
        self.state.losses.iter().copied()
    }

    /// Every delivery that is held, with why.
    pub fn held(
        &self,
    ) -> impl Iterator<Item = (MessageId, Option<SubscriptionId>, HoldReason)> + '_ {
        self.state.messages.values().flat_map(|m| {
            m.deliveries
                .iter()
                .filter_map(|(s, d)| Some((self.id(m.env.id), s.clone(), d.hold?)))
        })
    }

    /// The caller has seen [`losses`](Self::losses). The holds stay: each is
    /// lifted by [`unhold`](Self::unhold).
    pub fn acknowledge_losses(&mut self) -> Result<(), S> {
        self.enter()?;
        if self.state.losses.is_empty() {
            return Ok(());
        }
        self.transition(Record::LossesSeen)
    }

    // ── Owner ───────────────────────────────────────────────────────────────

    /// The tag of the program this queue belongs to.
    pub fn owner(&self) -> Option<&[u8]> {
        self.state.owner.as_deref()
    }

    /// Makes `mark` the queue's owner, or checks that it already is. A queue
    /// that has accepted messages without an owner is not adopted.
    ///
    /// It is written by compacting, so a crash leaves the old log or the new
    /// one. It guards against opening the wrong queue; it is not
    /// authentication.
    ///
    /// A queue without a tag and with an unacknowledged loss answers
    /// [`QueueError::LossUnacknowledged`]. This includes a new medium whose
    /// very first open was cut by a power failure: it reports a `Torn` loss on
    /// an empty queue. Inspect [`losses`](Queue::losses), then call
    /// [`acknowledge_losses`](Queue::acknowledge_losses) before claiming.
    pub fn claim_owner(&mut self, mark: &[u8]) -> Result<(), S> {
        self.enter()?;
        if mark.is_empty() || mark.len() > MAX_OWNER {
            return Err(QueueError::TooLarge);
        }
        match &self.state.owner {
            Some(had) if had == mark => return Ok(()),
            Some(_) => return Err(QueueError::OtherOwner),
            // A loss may have taken the tag itself.
            None if !self.state.losses.is_empty() => return Err(QueueError::LossUnacknowledged),
            None if self.state.next_id != 1 => return Err(QueueError::OtherOwner),
            None => {}
        }
        self.state.owner = Some(mark.to_vec());
        // A failure poisons the queue, so the tag in memory cannot be used.
        self.compact_now()
    }

    // ── Publishing ──────────────────────────────────────────────────────────

    /// Publishes a message, once per key. When this returns `New`, it is
    /// durable.
    pub fn publish(&mut self, p: Publish<'_>) -> Result<Published, S> {
        self.enter()?;
        if p.meta.len() > usize::from(self.config.max_meta)
            || p.payload.len() > self.config.max_payload as usize
        {
            return Err(QueueError::TooLarge);
        }
        if let Some(known) = self.known(&p.key, &p.fingerprint)? {
            return Ok(known);
        }
        let env = Envelope {
            id: ItemId(self.state.next_id),
            topic: p.topic,
            priority: p.priority,
            deadline: p.deadline,
            cost: p.cost,
            expires: p.expires,
            latest: p.latest,
            key: p.key,
            fp: p.fingerprint,
            replay_of: None,
            meta: p.meta.to_vec(),
        };
        self.store(env, p.payload.to_vec())
    }

    /// What a publish key already stands for.
    fn known(&self, key: &Key, fp: &Fingerprint) -> Result<Option<Published>, S> {
        Ok(match self.state.keys.decide(key, fp) {
            Begin::Fresh => None,
            // The queue never puts a hold on its key table: what may have
            // been lost is held delivery by delivery. So fail closed.
            Begin::Held => return Err(QueueError::BadRecord),
            Begin::Conflict => Some(Published::Conflict),
            Begin::InProgress(note) => {
                let bytes = note.as_bytes().try_into().unwrap_or([0; 8]);
                let id = ItemId(u64::from_le_bytes(bytes));
                self.state.messages.get(&id).ok_or(QueueError::BadRecord)?;
                Some(Published::Duplicate(self.id(id), MessageState::Live))
            }
            Begin::Replay(outcome) => {
                let (id, state) = read_outcome(&outcome).ok_or(QueueError::BadRecord)?;
                Some(Published::Duplicate(self.id(id), state))
            }
        })
    }

    /// The part of a publish that `replay` shares.
    fn store(&mut self, env: Envelope, payload: Vec<u8>) -> Result<Published, S> {
        if self.state.outdated(&env.topic, &env.latest) {
            return Ok(Published::Superseded);
        }
        if self.state.messages.len() as u64 >= u64::from(self.config.max_messages)
            || self.state.next_id > MAX_ID
        {
            return Err(QueueError::Full);
        }
        self.topic_has_room(&env.topic)?;
        if let Some((key, _)) = &env.latest {
            let known = self
                .state
                .latest
                .contains_key(&(env.topic.clone(), key.clone()));
            if !known && self.state.latest.len() as u64 >= u64::from(self.config.max_compact_keys) {
                return Err(QueueError::Full);
            }
        }
        let id = env.id;
        let begin = Op::Begin {
            key: env.key.clone(),
            fp: env.fp,
            note: note_of(id),
        };
        self.state
            .keys
            .check(&begin)
            .map_err(|_| QueueError::KeyTableFull)?;
        let more = (env.key.as_bytes().len(), env.meta.len(), payload.len());
        if !self.snapshot_fits(Some(more)) {
            return Err(QueueError::Full);
        }
        let at = self.wall_secs();
        self.transition(Record::Publish { env, at, payload })?;
        if flawed!(self.state.switches, split_key) {
            self.commit(Record::Key { op: begin })?;
        }
        Ok(Published::New(self.id(id)))
    }

    /// Withdraws a message no delivery of which has been leased or ended.
    pub fn cancel(&mut self, id: MessageId) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        let at = self.wall_secs();
        self.transition(Record::Cancel { id, at })
    }

    /// Changes priority and deadline in one record. The id, and with it the
    /// publish order, does not change. Refused while leased.
    pub fn reprioritize(
        &mut self,
        id: MessageId,
        priority: Priority,
        deadline: Option<WallSecs>,
    ) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        if flawed!(self.state.switches, split_reprioritize) {
            // The mutant: two records.
            let old = self.state.live(id).map_err(refusal)?.env.deadline;
            self.transition(Record::Reprioritize {
                id,
                priority,
                deadline: old,
            })?;
        }
        self.transition(Record::Reprioritize {
            id,
            priority,
            deadline,
        })
    }

    /// Re-addresses an undelivered message, keeping its id, and its attempts,
    /// hold and fence.
    pub fn transfer(&mut self, id: MessageId, to: &TopicId) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        let m = self.state.live(id).map_err(refusal)?;
        if !m.undelivered() || m.maybe_delivered() || self.state.outdated(to, &m.env.latest) {
            return Err(QueueError::NotAllowed);
        }
        if m.env.topic == *to {
            return Ok(());
        }
        if let Some((key, _)) = m.env.latest.clone() {
            let known = self.state.latest.contains_key(&(to.clone(), key));
            if !known && self.state.latest.len() as u64 >= u64::from(self.config.max_compact_keys) {
                return Err(QueueError::Full);
            }
        }
        self.topic_has_room(to)?;
        let at = self.wall_secs();
        self.transition(Record::Transfer {
            id,
            topic: to.clone(),
            at,
        })
    }

    // ── Subscribing ─────────────────────────────────────────────────────────

    /// Makes `name` a durable subscription of `topic`. Nothing to do if it is.
    pub fn subscribe(&mut self, topic: &TopicId, name: &SubscriptionId) -> Result<(), S> {
        self.enter()?;
        if self.state.subscribed(topic, name) {
            return Ok(());
        }
        let held = self.state.subscribers.get(topic).map_or(0, BTreeSet::len);
        if held >= usize::from(self.config.max_subscriptions)
            || (held == 0 && self.state.subscribers.len() >= usize::from(self.config.max_topics))
        {
            return Err(QueueError::Full);
        }
        self.configurable(topic)?;
        self.transition(Record::Subscribe {
            topic: topic.clone(),
            subscription: name.clone(),
        })
    }

    /// Leases the first eligible message of this subscription under the
    /// topic's policy. Why it came first is not the caller's business.
    pub fn claim_next(
        &mut self,
        topic: &TopicId,
        name: &SubscriptionId,
        options: &ClaimOptions<'_>,
    ) -> Result<Claim, S> {
        let now = self.enter()?;
        if !self.state.subscribed(topic, name) {
            return Err(QueueError::NotFound);
        }
        // A topic whose settings became unusable while running hands out
        // nothing (and, above all, loses nothing).
        self.configurable(topic)?;
        let mut ignored = Vec::new();
        // A lease past its deadline is over whether or not anybody has run
        // `maintain`: record that first, so a dead consumer neither holds a
        // place under `max_in_flight` nor keeps its message.
        if !flawed!(self.state.switches, lapse_only_in_maintain) {
            self.lapse_due(Some(topic), &mut ignored)?;
        }
        self.expire_due(Some(topic), &mut ignored)?;
        self.exhaust_due(&mut ignored)?;
        let settings = self.policies.settings(topic);
        let mono = self.time.mono();
        // One pass: the leases out, and the compact keys that are occupied.
        let mut in_flight = 0;
        let mut busy = BTreeSet::new();
        let slot = Some(name.clone());
        for m in self
            .state
            .messages
            .values()
            .filter(|m| m.env.topic == *topic)
        {
            let state = m.deliveries.get(&slot).map(|d| d.state);
            in_flight += u32::from(state == Some(DeliveryState::Leased));
            // Out, or possibly out: its consumer may still be at work.
            if m.deliveries
                .get(&slot)
                .is_some_and(Delivery::keeps_key_busy)
            {
                busy.extend(m.env.latest.as_ref().map(|l| l.0.clone()));
            }
        }
        if flawed!(self.state.switches, ignore_key) {
            busy.clear();
        }
        if in_flight >= u32::from(settings.max_in_flight) {
            return Ok(Claim::AtCapacity);
        }
        let Some(index) = self.indexes.get_mut(&(topic.clone(), name.clone())) else {
            return Ok(Claim::Empty);
        };
        let incarnation = self.state.incarnation;
        let messages = &self.state.messages;
        let accept = |id: ItemId| {
            let Some(m) = messages.get(&id) else {
                return false;
            };
            m.run
                .not_before
                .get(name)
                .is_none_or(|wait| wait.is_expired(mono))
                && m.env.latest.as_ref().is_none_or(|l| !busy.contains(&l.0))
                && options
                    .accept
                    .is_none_or(|accept| accept(&m.view(incarnation)))
        };
        let filter = Filter {
            budget: options.budget,
            accept: Some(&accept),
        };
        let id = match index.first(now, &filter) {
            Pick::Item(id) => id,
            Pick::Empty => return Ok(Claim::Empty),
            Pick::NoneEligible { scan_limited } => return Ok(Claim::NoneEligible { scan_limited }),
        };
        let fences = self.state.live(id).map_err(refusal)?.fences;
        let fence = fence::next(fences).ok_or(QueueError::Full)?;
        let length = options.lease.or(self.config.lease);
        self.transition(Record::Claim {
            id,
            subscription: name.clone(),
            fence,
        })?;
        let m = self
            .state
            .messages
            .get_mut(&id)
            .ok_or(QueueError::NotFound)?;
        m.run
            .leases
            .insert(name.clone(), Lease::starting(mono, length));
        Ok(Claim::Message(Claimed {
            token: ClaimToken {
                id: MessageId {
                    number: id.0,
                    incarnation,
                },
                subscription: name.clone(),
                fence,
            },
            view: m.view(incarnation),
        }))
    }

    /// The fencing check: only the lease with the current fence, while it
    /// stands. A lease is over from the instant of its deadline, the same
    /// boundary [`maintain`](Self::maintain) uses, so nothing depends on how
    /// often anybody calls it.
    fn current(&self, token: &ClaimToken, mono: Ticks) -> Result<&Message, S> {
        let lapses = !flawed!(self.state.switches, lapse_only_in_maintain);
        let id = self.number(token.id)?;
        let slot = Some(token.subscription.clone());
        let m = self.state.messages.get(&id).ok_or(QueueError::StaleClaim)?;
        let over = m
            .run
            .leases
            .get(&token.subscription)
            .is_some_and(|lease| lease.lapsed(mono));
        match m.deliveries.get(&slot) {
            Some(d)
                if d.state == DeliveryState::Leased
                    && (fence::admits(d.fence, token.fence)
                        || flawed!(self.state.switches, accept_stale))
                    && !(over && lapses) =>
            {
                Ok(m)
            }
            _ => Err(QueueError::StaleClaim),
        }
    }

    /// Whether this very fence was acknowledged already.
    fn already_acked(&self, token: &ClaimToken) -> bool {
        let Ok(id) = self.number(token.id) else {
            return false;
        };
        let slot = Some(token.subscription.clone());
        match self.state.messages.get(&id) {
            Some(m) => m.deliveries.get(&slot).is_some_and(|d| {
                d.fence == token.fence
                    && matches!(d.state, DeliveryState::Acked | DeliveryState::Owned)
            }),
            None => self
                .state
                .summary(id)
                .is_some_and(|s| s.acked.iter().any(|a| a.0 == slot && a.1 == token.fence)),
        }
    }

    /// Restarts the lease, for the length it was given. Writes nothing.
    pub fn renew(&mut self, token: &ClaimToken) -> Result<(), S> {
        self.enter()?;
        let mono = self.time.mono();
        let id = self.current(token, mono)?.env.id;
        if let Some(lease) = self
            .state
            .messages
            .get_mut(&id)
            .and_then(|m| m.run.leases.get_mut(&token.subscription))
        {
            lease.renew(mono);
        }
        Ok(())
    }

    /// The message arrived. A repeat with the same fence gets the same answer.
    pub fn ack(&mut self, token: &ClaimToken) -> Result<(), S> {
        self.enter()?;
        if self.already_acked(token) {
            return Ok(());
        }
        let mono = self.time.mono();
        let m = self.current(token, mono)?;
        let id = m.env.id;
        let keyed = m.env.latest.is_some();
        let release = self.policies.settings(&m.env.topic).key_release;
        let hold_key = keyed && release == KeyRelease::OnComplete;
        let at = self.wall_secs();
        let split = flawed!(self.state.switches, split_ack) && !hold_key;
        self.transition(Record::Ack {
            id,
            subscription: token.subscription.clone(),
            // The mutant: one transition written as two records.
            hold_key: hold_key || split,
            at,
        })?;
        if split {
            self.transition(Record::Complete {
                id,
                subscription: token.subscription.clone(),
                at,
            })?;
        }
        Ok(())
    }

    /// Gives a lease back without counting an attempt. With a `hold` reason,
    /// the delivery is not offered until [`unhold`](Self::unhold).
    pub fn release(&mut self, token: &ClaimToken, hold: Option<HoldReason>) -> Result<(), S> {
        self.enter()?;
        let mono = self.time.mono();
        let id = self.current(token, mono)?.env.id;
        let at = self.wall_secs();
        self.transition(Record::Release {
            id,
            subscription: token.subscription.clone(),
            hold,
            at,
        })
    }

    /// Lifts a hold: a waiting delivery is offered again, a dead one may be
    /// replayed. Nothing to do for a waiting delivery that is not held.
    ///
    /// For a [`HoldReason::Torn`] hold this is **the** human decision that the
    /// message was not delivered already (or that delivering it twice is
    /// fine). Never call it from a retry loop. A held delivery whose compact
    /// key has moved on becomes `Superseded` instead of being offered.
    pub fn unhold(&mut self, id: MessageId, name: &SubscriptionId) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        let d = self
            .state
            .delivery(id, &Some(name.clone()))
            .map_err(refusal)?;
        if d.state == DeliveryState::Waiting && d.hold.is_none() {
            return Ok(());
        }
        self.transition(Record::Unhold {
            id,
            subscription: name.clone(),
        })
    }

    /// The end of an `Owned` delivery: frees its compact key. Nothing to do if
    /// it has ended acknowledged already.
    pub fn complete(&mut self, id: MessageId, name: &SubscriptionId) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        let slot = Some(name.clone());
        let done = match self.state.messages.get(&id) {
            Some(m) => m
                .deliveries
                .get(&slot)
                .is_some_and(|d| d.state == DeliveryState::Acked),
            None => self
                .state
                .summary(id)
                .is_some_and(|s| s.acked.iter().any(|a| a.0 == slot)),
        };
        if done {
            return Ok(());
        }
        let at = self.wall_secs();
        self.transition(Record::Complete {
            id,
            subscription: name.clone(),
            at,
        })
    }

    // ── Dead letters ────────────────────────────────────────────────────────

    /// The dead letters of `topic`, by message and subscription.
    pub fn dead(&self, topic: &TopicId) -> impl Iterator<Item = DeadLetter> + '_ {
        let mut out = Vec::new();
        for m in self
            .state
            .messages
            .values()
            .filter(|m| m.env.topic == *topic)
        {
            for (subscription, d) in &m.deliveries {
                if let DeliveryState::Dead { reason, at } = d.state {
                    out.push(DeadLetter {
                        id: self.id(m.env.id),
                        subscription: subscription.clone(),
                        reason,
                        failures: d.failures,
                        at,
                        hold: d.hold,
                    });
                }
            }
        }
        out.into_iter()
    }

    /// Publishes a dead letter again, under a new key, and discards the dead
    /// delivery: one record.
    pub fn replay(
        &mut self,
        id: MessageId,
        subscription: Option<&SubscriptionId>,
        again: Replay,
    ) -> Result<Published, S> {
        self.enter()?;
        let id = self.number(id)?;
        if let Some(known) = self.known(&again.key, &again.fingerprint)? {
            return Ok(known);
        }
        let slot = subscription.cloned();
        let d = self.state.delivery(id, &slot).map_err(refusal)?;
        // A dead letter whose records may be incomplete might have been
        // delivered already: `unhold` first.
        let dead = matches!(d.state, DeliveryState::Dead { .. });
        if !dead || d.maybe_delivered() {
            return Err(QueueError::NotAllowed);
        }
        let mut payload = Vec::new();
        self.payload_of_live(id, &mut payload)?;
        let old = &self.state.live(id).map_err(refusal)?.env;
        let env = Envelope {
            id: ItemId(self.state.next_id),
            expires: again.expires,
            key: again.key,
            fp: again.fingerprint,
            replay_of: Some((id, slot)),
            ..old.clone()
        };
        self.store(env, payload)
    }

    /// A person gives up on a dead letter.
    pub fn discard(
        &mut self,
        id: MessageId,
        subscription: Option<&SubscriptionId>,
    ) -> Result<(), S> {
        self.enter()?;
        let id = self.number(id)?;
        let at = self.wall_secs();
        self.transition(Record::Discard {
            id,
            subscription: subscription.cloned(),
            at,
        })
    }

    // ── Looking after ───────────────────────────────────────────────────────

    /// Expires what is past its deliver-by time on the wall clock. With no
    /// clock, nothing expires.
    fn expire_due(&mut self, topic: Option<&TopicId>, notices: &mut Vec<Notice>) -> Result<(), S> {
        let Some(wall) = self.time.wall() else {
            return Ok(());
        };
        let due: Vec<ItemId> = self
            .state
            .messages
            .values()
            .filter(|m| topic.is_none_or(|t| m.env.topic == *t))
            .filter(|m| !m.expired && m.env.expires.is_some_and(|by| wall >= by))
            .map(|m| m.env.id)
            .collect();
        for id in due {
            let was: Vec<Option<SubscriptionId>> = self.waiting_of(id);
            self.transition(Record::Expire {
                id,
                at: Some(wall.0),
            })?;
            for s in was {
                notices.push(Notice::DeadLettered(self.id(id), s, DeadReason::Expired));
            }
        }
        Ok(())
    }

    fn waiting_of(&self, id: ItemId) -> Vec<Option<SubscriptionId>> {
        let deliveries = self.state.messages.get(&id).map(|m| m.deliveries.iter());
        deliveries
            .into_iter()
            .flatten()
            .filter(|(_, d)| d.state == DeliveryState::Waiting)
            .map(|(s, _)| s.clone())
            .collect()
    }

    /// Dead-letters what has used up its attempts.
    fn exhaust_due(&mut self, notices: &mut Vec<Notice>) -> Result<(), S> {
        let mut due = Vec::new();
        for m in self.state.messages.values() {
            let max = self.policies.settings(&m.env.topic).max_attempts;
            // Zero is a configuration error, never a verdict on a message.
            if max == 0 {
                continue;
            }
            for (subscription, d) in &m.deliveries {
                let waiting = d.state == DeliveryState::Waiting;
                if let (Some(s), true) = (subscription, waiting && d.failures >= max) {
                    due.push((m.env.id, s.clone()));
                }
            }
        }
        let at = self.wall_secs();
        for (id, subscription) in due {
            self.transition(Record::Exhaust {
                id,
                subscription: subscription.clone(),
                at,
            })?;
            notices.push(Notice::DeadLettered(
                self.id(id),
                Some(subscription),
                DeadReason::TooManyAttempts,
            ));
        }
        Ok(())
    }

    /// Records the end of every lease past its deadline (of `topic`, or of
    /// all), one `LeaseExpired` record each.
    fn lapse_due(&mut self, topic: Option<&TopicId>, notices: &mut Vec<Notice>) -> Result<(), S> {
        let mono = self.time.mono();
        let lapsed: Vec<(ItemId, SubscriptionId)> = self
            .state
            .messages
            .values()
            .filter(|m| topic.is_none_or(|t| m.env.topic == *t))
            .flat_map(|m| {
                m.run
                    .leases
                    .iter()
                    .filter(|(s, l)| {
                        l.lapsed(mono)
                            && m.deliveries
                                .get(&Some((*s).clone()))
                                .is_some_and(|d| d.state == DeliveryState::Leased)
                    })
                    .map(|(s, _)| (m.env.id, s.clone()))
            })
            .collect();
        for (id, subscription) in lapsed {
            self.lapse(id, subscription, mono, notices)?;
        }
        Ok(())
    }

    /// Ends lapsed leases, expires, dead-letters, forgets expired keys and
    /// compacts when less than a segment is free.
    pub fn maintain(&mut self) -> Result<Vec<Notice>, S> {
        self.enter()?;
        let mut notices = Vec::new();
        self.lapse_due(None, &mut notices)?;
        self.expire_due(None, &mut notices)?;
        self.exhaust_due(&mut notices)?;
        let wall = self.wall_secs();
        for op in self.state.keys.expire_ops(wall, usize::MAX) {
            if let Op::Expire { key } = op {
                self.commit(Record::ExpireKey { key })?;
            }
        }
        if self.log.free_bytes() < u64::from(self.geometry.segment_bytes) {
            self.compact_now()?;
        }
        Ok(notices)
    }

    fn lapse(
        &mut self,
        id: ItemId,
        subscription: SubscriptionId,
        mono: Ticks,
        notices: &mut Vec<Notice>,
    ) -> Result<(), S> {
        let at = self.wall_secs();
        let topic = &self.state.live(id).map_err(refusal)?.env.topic;
        let hold = self.policies.settings(topic).lapse == LapsePolicy::Hold;
        self.transition(Record::LeaseExpired {
            id,
            subscription: subscription.clone(),
            hold,
            at,
        })?;
        let public = self.id(id);
        notices.push(Notice::LeaseReturned(public, subscription.clone()));
        let Some(m) = self.state.messages.get_mut(&id) else {
            return Ok(());
        };
        let base = self.policies.settings(&m.env.topic).backoff;
        match m.deliveries.get(&Some(subscription.clone())) {
            Some(d) if d.state == DeliveryState::Waiting => {
                let until = fence::deadline(mono, backoff(base, d.failures));
                m.run.not_before.insert(subscription, until);
            }
            Some(Delivery {
                state: DeliveryState::Dead { reason, .. },
                ..
            }) => notices.push(Notice::DeadLettered(public, Some(subscription), *reason)),
            _ => {}
        }
        Ok(())
    }

    /// Rewrites the log as just the live state. Appends do this on their own
    /// when space runs out.
    ///
    /// Holds survive it. In particular a dead letter held in doubt
    /// ([`HoldReason::Lapsed`], `Torn` or `Salvaged`) still keeps its compact
    /// key busy, until [`unhold`](Queue::unhold) or
    /// [`discard`](Queue::discard).
    pub fn compact(&mut self) -> Result<(), S> {
        self.enter()?;
        self.compact_now()
    }

    fn compact_now(&mut self) -> Result<(), S> {
        let mut plan = Vec::new();
        plan.push(Step::Meta);
        for (topic, names) in &self.state.subscribers {
            plan.extend(names.iter().map(|s| {
                Step::Ready(Box::new(Record::Subscriber {
                    topic: topic.clone(),
                    subscription: s.clone(),
                }))
            }));
        }
        plan.extend(self.state.latest.iter().map(|((topic, key), &sequence)| {
            Step::Ready(Box::new(Record::Latest {
                topic: topic.clone(),
                key: key.clone(),
                sequence,
            }))
        }));
        plan.extend(self.state.messages.keys().map(|&id| Step::Message(id)));
        plan.extend((0..self.state.history.len()).map(Step::History));
        plan.extend(
            self.state
                .keys
                .snapshot_ops()
                .map(|op| Step::Ready(Box::new(Record::Key { op }))),
        );
        let mut source = Snapshot {
            state: &self.state,
            plan: plan.into_iter(),
            last: None,
            moved: Vec::new(),
        };
        let result = self.log.compact(&mut source);
        let moved = source.moved;
        if let Err(e) = result {
            self.poisoned = true;
            return Err(damage(e));
        }
        for (id, at) in moved {
            if let Some(m) = self.state.messages.get_mut(&id) {
                m.run.at = Some(at);
            }
        }
        Ok(())
    }

    // ── Looking ─────────────────────────────────────────────────────────────

    /// The lowest id on this subscription whose place the ordering policy
    /// could not finish working out (it kept failing). The message is not
    /// lost: it is offered after everything else. Somebody should look at the
    /// policy.
    pub fn stuck(&self, topic: &TopicId, name: &SubscriptionId) -> Option<MessageId> {
        self.indexes
            .get(&(topic.clone(), name.clone()))
            .and_then(ReadyIndex::stuck)
            .map(|id| self.id(id))
    }

    /// Reads the payload of a live message from the medium into `out`. A read
    /// failure does not poison the queue.
    pub fn payload(&mut self, id: MessageId, out: &mut Vec<u8>) -> Result<(), S> {
        let id = self.number(id)?;
        self.payload_of_live(id, out)
    }

    fn payload_of_live(&mut self, id: ItemId, out: &mut Vec<u8>) -> Result<(), S> {
        let m = self.state.live(id).map_err(refusal)?;
        let at = m.run.at.ok_or(QueueError::BadRecord)?;
        let mut bytes = Vec::new();
        self.log.read(at, &mut bytes).map_err(damage)?;
        *out = payload_of(&bytes, id).ok_or(QueueError::BadRecord)?;
        Ok(())
    }

    /// The message, live or remembered; `None` if neither. An id of another
    /// incarnation is [`QueueError::StaleIncarnation`], not "no such message".
    pub fn get(&self, id: MessageId) -> Result<Option<MessageView>, S> {
        let id = self.number(id)?;
        let incarnation = self.state.incarnation;
        Ok(match self.state.messages.get(&id) {
            Some(m) => Some(m.view(incarnation)),
            None => self.state.summary(id).map(|s| s.view(incarnation)),
        })
    }

    /// Topics with subscriptions, messages or history.
    pub fn topics(&self) -> impl Iterator<Item = TopicId> + '_ {
        let mut topics: BTreeSet<TopicId> = self.state.subscribers.keys().cloned().collect();
        topics.extend(self.state.messages.values().map(|m| m.env.topic.clone()));
        topics.extend(self.state.history.iter().map(|s| s.topic.clone()));
        topics.into_iter()
    }

    /// Every message of `topic`, live and remembered, by id.
    pub fn messages(&self, topic: &TopicId) -> impl Iterator<Item = MessageView> + '_ {
        let mut views: Vec<MessageView> = self
            .state
            .messages
            .values()
            .filter(|m| m.env.topic == *topic)
            .map(|m| m.view(self.state.incarnation))
            .collect();
        let past = self.state.history.iter().filter(|s| s.topic == *topic);
        views.extend(past.map(|s| s.view(self.state.incarnation)));
        views.sort_by_key(|v| v.id);
        views.into_iter()
    }
}

/// The payload inside the record that stored it.
fn payload_of(bytes: &[u8], id: ItemId) -> Option<Vec<u8>> {
    match decode(bytes).ok()? {
        Record::Publish { env, payload, .. } if env.id == id => Some(payload),
        Record::Message(m) if m.env.id == id => Some(m.payload),
        _ => None,
    }
}

/// One record of a snapshot, to be produced.
enum Step {
    Meta,
    Message(ItemId),
    History(usize),
    Ready(Box<Record>),
}

struct Snapshot<'a, I> {
    state: &'a State,
    plan: I,
    last: Option<ItemId>,
    /// Where each message's record went; used only if compaction succeeds.
    moved: Vec<(ItemId, Position)>,
}

impl<E, I: Iterator<Item = Step>> SnapshotSource<E> for Snapshot<'_, I> {
    fn next(
        &mut self,
        old: &mut dyn RecordReader<E>,
        out: &mut Vec<u8>,
    ) -> core::result::Result<bool, LogError<E>> {
        self.last = None;
        let Some(step) = self.plan.next() else {
            return Ok(false);
        };
        let switches = self.state.switches;
        // Every step names something that exists; a miss means damage.
        let damaged = LogError::BadPosition;
        let record = match step {
            Step::Meta => Record::Meta {
                next_id: self.state.next_id,
                epoch: self.state.epoch,
                incarnation: self.state.incarnation,
                losses: self.state.losses.clone(),
                owner: match flawed!(switches, snapshot_drops_owner) {
                    true => None,
                    false => self.state.owner.clone(),
                },
            },
            Step::Message(id) => {
                let m = self.state.messages.get(&id).ok_or(damaged)?;
                let at = m.run.at.ok_or(LogError::BadPosition)?;
                let mut bytes = Vec::new();
                old.read(at, &mut bytes)?;
                let payload = payload_of(&bytes, id).ok_or(LogError::BadPosition)?;
                let mut rec = MessageRec {
                    env: m.env.clone(),
                    expired: m.expired,
                    fences: m.fences,
                    deliveries: m
                        .deliveries
                        .iter()
                        .map(|(s, d)| (s.clone(), d.clone()))
                        .collect(),
                    payload,
                };
                for (_, d) in &mut rec.deliveries {
                    if flawed!(switches, snapshot_drops_hold) {
                        d.hold = None;
                    }
                    if flawed!(switches, snapshot_drops_failures) {
                        d.failures = 0;
                    }
                }
                if flawed!(switches, snapshot_drops_priority) {
                    rec.env.priority = Priority::default();
                }
                if flawed!(switches, snapshot_resets_fence) {
                    rec.fences = 0;
                }
                self.last = Some(id);
                Record::Message(rec)
            }
            Step::History(n) => Record::History(self.state.history.get(n).ok_or(damaged)?.clone()),
            Step::Ready(record) => *record,
        };
        *out = record.encode();
        Ok(true)
    }

    fn placed(&mut self, at: Position) {
        if let Some(id) = self.last {
            self.moved.push((id, at));
        }
    }
}

/// The mutant of "damage is detected, never applied": keeps what can be kept of
/// a damaged log. Only a test switch reaches it.
#[cfg(test)]
struct Salvaging<M: LogMedium> {
    medium: M,
    limits: LogLimits,
}

#[cfg(test)]
impl<M: LogMedium> RecordSource for Salvaging<M> {
    type Error = M::Error;
    type Store = Log<M>;

    fn geometry(&self) -> Geometry {
        self.medium.geometry()
    }

    fn limits(&self) -> LogLimits {
        self.limits
    }

    fn replay(
        mut self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> core::result::Result<(Log<M>, Recovery), LogError<M::Error>> {
        match Log::open(&mut self.medium, self.limits, &mut |_, _| {}) {
            Ok(_) => Log::open(self.medium, self.limits, visit),
            Err(_) => Log::open_salvage(self.medium, self.limits, visit),
        }
    }
}
