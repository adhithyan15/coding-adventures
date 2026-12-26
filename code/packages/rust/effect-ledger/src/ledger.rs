//! The ledger: the state machine, made durable. Moved from the queue of DQ02
//! revision 1.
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
//! may not be on the medium, so the ledger is **poisoned** and every later
//! change is refused until it is reopened: the reopened state is the truth.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use idempotency_store::{Begin as KeyBegin, Key, Op, Retention};
use mono_clock::{MonoClock, Ticks, Wait};
use record_log::{
    Entry, Geometry, Log, LogError, LogLimits, LogMedium, LogSource, Position, RecordReader,
    RecordSource, RecordStore, SnapshotSource, Tail,
};

use crate::record::{
    decode, worst_entry, worst_history, Attempt, Decided, DecodeError, How, Record, EVENT_KEYS,
    MESSAGE_KEYS, WORST_KEY,
};
use crate::space::Packer;
#[cfg(test)]
use crate::state::Switches;
use crate::state::{flaw, note, outcome_of, read_outcome, Illegal, State};
use crate::types::*;

/// One reading of the injected clock, in the shape [`Wait::after`] takes.
struct At(Ticks);

impl MonoClock for At {
    fn now(&self) -> Ticks {
        self.0
    }
}

/// The durable record of effects. See the crate documentation.
///
/// `S` is the log it keeps its records in: [`record_log::Log`] on a medium, or
/// anything else that implements [`RecordStore`].
pub struct Ledger<S: RecordStore> {
    log: S,
    geometry: Geometry,
    reserve: u16,
    config: LedgerConfig,
    time: Box<dyn TimeSource>,
    pub(crate) state: State,
    /// The sequence number of this run's opening record.
    run: u64,
    /// This run's number from the injected source.
    nonce: u64,
    poisoned: bool,
}

type Result<T, S> = core::result::Result<T, LedgerError<<S as RecordStore>::Error>>;

fn refusal<E>(illegal: Illegal) -> LedgerError<E> {
    match illegal {
        Illegal::NotFound => LedgerError::NotFound,
        Illegal::State(state) => LedgerError::NotAllowed { state },
        Illegal::Bad => LedgerError::BadRecord,
    }
}

/// A position that no longer holds a record is damage, not a caller's mistake.
fn damage<E>(error: LogError<E>) -> LedgerError<E> {
    match error {
        LogError::BadPosition => LedgerError::BadRecord,
        other => LedgerError::Log(other),
    }
}

/// What `open` answers.
type Opened<S> =
    core::result::Result<(Ledger<S>, Reopened), LedgerError<<S as RecordStore>::Error>>;

impl<M: LogMedium> Ledger<Log<M>> {
    /// Recovers the ledger from `medium` and starts a new run, named by a
    /// number drawn from `nonces`: tokens given out before are void and every
    /// attempt that had begun is `InDoubt`.
    pub fn open(
        medium: M,
        limits: LogLimits,
        config: LedgerConfig,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
    ) -> Opened<Log<M>> {
        Self::open_on(LogSource { medium, limits }, config, time, nonces)
    }
}

#[cfg(test)]
impl<M: LogMedium> Ledger<Log<M>> {
    /// [`open`](Ledger::open) with bugs switched back on.
    pub(crate) fn open_with(
        medium: M,
        limits: LogLimits,
        config: LedgerConfig,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
        switches: Switches,
    ) -> Opened<Log<M>> {
        let mut retention = Self::retention(&config);
        if switches.evict_by_count {
            retention.max_completed = 4;
            retention.min_age = None;
        }
        let mut state = State::new(retention, config.history);
        state.switches = switches;
        if switches.salvage {
            let source = crate::salvaging::Salvaging { medium, limits };
            return Ledger::recover(source, config, time, nonces, state);
        }
        Ledger::recover(LogSource { medium, limits }, config, time, nonces, state)
    }
}

impl<S: RecordStore> Ledger<S> {
    /// [`open`](Ledger::open) over any [`RecordSource`].
    pub fn open_on<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        config: LedgerConfig,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
    ) -> Opened<S> {
        let state = State::new(Self::retention(&config), config.history);
        Self::recover(source, config, time, nonces, state)
    }

    /// The space rules of [`open`](Self::open), in one place.
    fn configured(geometry: Geometry, limits: LogLimits, config: &LedgerConfig) -> bool {
        let meta = usize::from(config.max_meta);
        let largest = worst_entry(meta, usize::from(config.max_checkpoint))
            .max(worst_history(meta))
            .max(WORST_KEY);
        let entry = worst_entry(meta, usize::from(config.max_checkpoint));
        let static_part = Packer::new(geometry).finish(config, entry, 0);
        limits.max_record as usize >= largest
            && limits.reserve_segments >= 1
            && u32::from(geometry.segments) > 2 * u32::from(limits.reserve_segments)
            // Strictly: one reserved segment is left for a salvage (space.rs).
            && static_part < u64::from(limits.reserve_segments)
            && config.max_attempts >= 1
    }

    /// Both key tables: nothing is evicted by count, and nothing younger than
    /// the retention time is ever offered for expiry.
    fn retention(config: &LedgerConfig) -> Retention {
        Retention {
            max_entries: config.max_keys,
            max_completed: 0,
            max_age: None,
            min_age: Some(config.retention_secs),
        }
    }

    fn recover<R: RecordSource<Store = S, Error = S::Error>>(
        source: R,
        config: LedgerConfig,
        time: Box<dyn TimeSource>,
        nonces: &mut dyn NonceSource,
        mut state: State,
    ) -> Opened<S> {
        let geometry = source.geometry();
        let limits = source.limits();
        let remembers = flaw!(state, accept_short_retention)
            || config.retention_secs > config.max_message_age_secs;
        if !remembers || !Self::configured(geometry, limits, &config) {
            return Err(LedgerError::BadConfig);
        }
        let mut failure = None;
        let mut visit = |_: Position, entry: Entry<'_>| {
            if failure.is_some() {
                return;
            }
            let (bytes, in_snapshot) = match entry {
                Entry::Snapshot(bytes) => (bytes, true),
                Entry::Record(bytes) => (bytes, false),
            };
            let record = match decode(bytes) {
                Ok(record) => record,
                Err(DecodeError::Unknown) => return failure = Some(LedgerError::UnknownRecord),
                Err(DecodeError::Bad) => return failure = Some(LedgerError::BadRecord),
            };
            let two_record_mutant = flaw!(state, split_key) || flaw!(state, split_event);
            // A hold is written when it is taken and again in every snapshot.
            let placed_well = matches!(record, Record::Hold { .. })
                || record.is_snapshot() == in_snapshot
                || (two_record_mutant && matches!(record, Record::Key { .. }));
            if !placed_well || state.apply(record).is_err() {
                failure = Some(LedgerError::BadRecord);
            }
        };
        let (log, recovery) = source.replay(&mut visit).map_err(LedgerError::Log)?;
        if let Some(e) = failure {
            return Err(e);
        }
        if !state.consistent() {
            return Err(LedgerError::BadRecord);
        }
        let mut ledger = Ledger {
            log,
            geometry,
            reserve: limits.reserve_segments,
            config,
            time,
            state,
            run: 0,
            nonce: 0,
            poisoned: false,
        };
        // A torn open may have lost one record and a salvaged one any number.
        // A salvage is the worse of the two and covers a tear after it.
        let lost = match () {
            _ if flaw!(ledger.state, ignore_loss) => None,
            _ if recovery.salvaged => Some(HoldReason::Salvaged),
            _ => (recovery.tail == Tail::Torn).then_some(HoldReason::Torn),
        };
        let in_doubt = ledger
            .state
            .entries
            .values()
            .filter(|e| match e.rec.state {
                EntryState::Began => true,
                EntryState::Rearmed => lost.is_some(),
                _ => false,
            })
            .map(|e| e.rec.begin.message.clone())
            .collect();
        // The hold is the first append: it ends the log's own warning.
        if let Some(cause) = lost {
            ledger.hold(cause)?;
        }
        // The run is named twice over: by its opening record's sequence number
        // and by a random one, which holds even where rot hid a segment and
        // the log issues its numbers again. No nonce, no run.
        ledger.nonce = ledger.draw(nonces).ok_or(LedgerError::NoNonce)?;
        let nonce = ledger.nonce;
        ledger.run = ledger.commit(Record::Open { nonce })?.lsn.0;
        Ok((ledger, Reopened { in_doubt, recovery }))
    }

    /// A value that is neither 0, the last run's, nor one a live entry
    /// carries. A source that keeps offering those is not random.
    fn draw(&self, nonces: &mut dyn NonceSource) -> Option<u64> {
        (0..4).filter_map(|_| nonces.nonce()).find(|&n| {
            n != 0
                && n != self.state.nonce
                && self.state.entries.values().all(|e| e.rec.begin.nonce != n)
        })
    }

    // ── Holds ───────────────────────────────────────────────────────────────

    /// Takes a hold, durably.
    fn hold(&mut self, cause: HoldReason) -> Result<(), S> {
        let record = Record::Hold { cause, set: true };
        // In memory first: if the log is full, the compaction that makes room
        // writes a snapshot, and that snapshot must already carry the hold.
        self.state.apply(record.clone()).map_err(refusal)?;
        if flaw!(self.state, hold_in_memory) {
            return Ok(());
        }
        self.commit(record).map(|_| ())
    }

    /// The most severe hold; `None` if nothing is held.
    pub fn held(&self) -> Option<HoldReason> {
        self.state.held()
    }

    /// A person has checked what a torn write may have cost. Other holds
    /// stay. **Never call this from a retry loop.**
    pub fn clear_torn_hold(&mut self) -> Result<(), S> {
        self.release(HoldReason::Torn, self.state.held_torn)
    }

    /// A person has checked everything a salvage may have cut. Other holds
    /// stay. **Never call this from a retry loop.**
    pub fn clear_salvage_hold(&mut self) -> Result<(), S> {
        self.release(HoldReason::Salvaged, self.state.held_salvaged)
    }

    /// **For a person only, never for code.** Lowers the forgotten mark, when a
    /// wall clock that ran far ahead has left it above every real publication
    /// time and so every new message answers [`Begun::TooOld`].
    ///
    /// The ledger can no longer tell a forgotten message from a new one, so it
    /// first takes a [`HoldReason::MarkReset`] hold: nothing begins until the
    /// person has checked what may be redelivered and calls
    /// [`clear_mark_reset_hold`](Self::clear_mark_reset_hold). Does nothing if
    /// there is no mark.
    pub fn reset_forgotten_mark(&mut self) -> Result<(), S> {
        self.usable()?;
        if self.state.forgotten.is_none() {
            return Ok(());
        }
        // The hold first: a crash between the two leaves the mark in place.
        self.hold(HoldReason::MarkReset)?;
        self.commit(Record::MarkReset).map(|_| ())
    }

    /// A person has checked what may be redelivered after a mark reset. Other
    /// holds stay. **Never call this from a retry loop.**
    pub fn clear_mark_reset_hold(&mut self) -> Result<(), S> {
        self.release(HoldReason::MarkReset, self.state.held_reset)
    }

    fn release(&mut self, cause: HoldReason, held: bool) -> Result<(), S> {
        self.usable()?;
        if !held {
            return Ok(());
        }
        // Unlike `hold`, nothing changes in memory until the log has it.
        self.commit(Record::Hold { cause, set: false }).map(|_| ())
    }

    // ── Plumbing ────────────────────────────────────────────────────────────

    fn usable(&self) -> Result<(), S> {
        match self.poisoned {
            true => Err(LedgerError::Log(LogError::Poisoned)),
            false => Ok(()),
        }
    }

    fn wall(&mut self) -> Option<u64> {
        self.time.wall().map(|w| w.0)
    }

    /// Whether a message the ledger does not hold may have been done and
    /// forgotten, or is too old to take.
    ///
    /// The first test is the safety rule, and reads no clock: a key is only
    /// forgotten by raising the forgotten mark to at least its publication
    /// time, so its redelivery is refused here whatever any clock says. The
    /// rest is the age limit, judged by the wall clock as it is now; the
    /// check on publications in the future keeps a publisher that runs far
    /// ahead from later raising the mark past everybody else.
    fn too_old(&mut self, published: Option<WallSecs>) -> bool {
        let wall = self.wall();
        let mark = self.state.forgotten;
        let Some(p) = published else {
            // With no publication time, only a ledger that has never seen a
            // clock or forgotten anything can say the message is new.
            return wall.is_some() || mark.is_some();
        };
        let max_age = self.config.max_message_age_secs;
        let ahead = self.config.retention_secs.saturating_sub(max_age);
        mark.is_some_and(|mark| p.0 <= mark)
            || wall.is_some_and(|now| {
                now.saturating_sub(p.0) >= max_age || p.0 > now.saturating_add(ahead)
            })
    }

    /// Appends one record (compacting first if the log is full) and applies
    /// it. Returns where it was written.
    fn commit(&mut self, record: Record) -> Result<Position, S> {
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
                return Err(LedgerError::Log(e));
            }
        };
        // The record was checked before it was written.
        self.state.apply(record).map_err(|_| {
            self.poisoned = true;
            LedgerError::BadRecord
        })?;
        Ok(at)
    }

    /// Checks, then commits.
    fn transition(&mut self, record: Record) -> Result<(), S> {
        self.state.check(&record).map_err(refusal)?;
        self.commit(record).map(|_| ())
    }

    fn token_entry(&self, token: &Token) -> Result<&crate::state::Entry, S> {
        match self.state.entries.get(&token.message) {
            Some(e) if flaw!(self.state, accept_stale) => Ok(e),
            Some(e)
                if e.rec.state == EntryState::Began
                    && token.epoch == self.run
                    && token.nonce == e.rec.begin.nonce
                    && token.attempt == e.rec.begin.attempt =>
            {
                Ok(e)
            }
            _ => Err(LedgerError::StaleToken),
        }
    }

    /// When the backend's time is up. [`Wait::after`] adds a tick, so this is
    /// never early.
    fn deadline_from_now(&mut self, within_secs: Option<u32>) -> Option<Wait> {
        let within = core::time::Duration::from_secs(u64::from(within_secs?));
        Some(Wait::after(&At(self.time.mono()), within))
    }

    /// Whether the snapshot would still fit with one more entry, and leave one
    /// reserved segment over.
    fn has_space(&self) -> bool {
        let worst = worst_entry(
            usize::from(self.config.max_meta),
            usize::from(self.config.max_checkpoint),
        );
        let entries = self.state.entries.len() as u64 + 1;
        let segments = Packer::new(self.geometry).finish(&self.config, worst, entries);
        segments < u64::from(self.reserve)
    }

    // ── Deliveries ──────────────────────────────────────────────────────────

    /// **Ask first, for every delivery.** What the ledger already knows about
    /// `message`. An attempt that began and has no end becomes `InDoubt`,
    /// durably: whoever began it is not the one asking now.
    pub fn delivered(&mut self, message: &Key) -> Result<Delivered, S> {
        self.usable()?;
        let held = self.state.held().is_some();
        let may_begin = |attempt| match held {
            true => Delivered::Held,
            false => Delivered::Begin { attempt },
        };
        if let Some(entry) = self.state.entries.get(message) {
            return Ok(match entry.rec.state {
                EntryState::Began => {
                    self.transition(Record::Lapsed {
                        message: message.clone(),
                    })?;
                    Delivered::InDoubt
                }
                EntryState::InDoubt => Delivered::InDoubt,
                EntryState::Awaiting => Delivered::Awaiting,
                state => may_begin(match state {
                    EntryState::Rearmed => entry.rec.begin.attempt.saturating_add(1),
                    _ => 1,
                }),
            });
        }
        match self.state.keys.completed(message) {
            Some(state) => Ok(Delivered::Ended(state)),
            // In progress with no entry: see `begin`.
            None if self.state.keys.contains(message) => Ok(Delivered::InDoubt),
            None => Ok(may_begin(1)),
        }
    }

    /// **Call before touching the outside world.** Once this returns a token,
    /// a crash leaves the message `InDoubt`, never silently beginnable.
    pub fn begin(&mut self, b: Begin<'_>) -> Result<Begun, S> {
        self.usable()?;
        if b.meta.len() > usize::from(self.config.max_meta) {
            return Err(LedgerError::TooLarge);
        }
        if self.state.held().is_some() {
            return Ok(Begun::Held);
        }
        let attempt = match self.state.entries.get(&b.message) {
            Some(e) => {
                if e.rec.begin.fp != b.fingerprint {
                    return Ok(Begun::Conflict);
                }
                if e.rec.state != EntryState::Rearmed {
                    return Ok(Begun::NotBeginnable(e.rec.state));
                }
                e.rec
                    .begin
                    .attempt
                    .checked_add(1)
                    .ok_or(LedgerError::Full)?
            }
            None => match self.state.keys.decide(&b.message, &b.fingerprint) {
                KeyBegin::Fresh => 1,
                // A key with no entry: the rest of its snapshot was lost. (The
                // `split_key` mutant writes its key late, so never gets here.)
                KeyBegin::InProgress(_) => return Ok(Begun::NotBeginnable(EntryState::InDoubt)),
                // The ledger never applies `Op::Hold` to its key tables.
                KeyBegin::Held => return Err(LedgerError::BadRecord),
                KeyBegin::Conflict => return Ok(Begun::Conflict),
                KeyBegin::Replay(outcome) => {
                    let (state, _) = read_outcome(&outcome).ok_or(LedgerError::BadRecord)?;
                    return Ok(Begun::NotBeginnable(state));
                }
            },
        };
        let new = !self.state.entries.contains_key(&b.message);
        if new && self.too_old(b.published) {
            return Ok(Begun::TooOld);
        }
        if let Some(by) = self.state.blocker(&b.scope) {
            return Ok(Begun::Blocked { by: by.clone() });
        }
        let fresh = !self.state.entries.contains_key(&b.message);
        let key_begin = Op::Begin {
            key: b.message.clone(),
            fp: b.fingerprint,
            note: note(),
        };
        if fresh {
            if self.state.entries.len() as u64 >= u64::from(self.config.max_entries) {
                return Err(LedgerError::Full);
            }
            self.state
                .keys
                .check(&key_begin)
                .map_err(|_| LedgerError::Full)?;
            if !self.has_space() {
                return Err(LedgerError::Full);
            }
        }
        let within = b.within_secs;
        let record = Record::Began(Attempt {
            message: b.message.clone(),
            fp: b.fingerprint,
            scope: b.scope,
            blocks: b.on_in_doubt == OnInDoubt::Block,
            attempt,
            policy_rev: b.policy_rev,
            within_secs: within,
            confirm_within: b.confirm_within,
            meta: b.meta.to_vec(),
            published: b.published.map(|p| p.0),
            nonce: self.nonce,
        });
        let deadline = self.deadline_from_now(within);
        self.transition(record)?;
        if !flaw!(self.state, no_commit) {
            self.transition(Record::BeganCommit {
                message: b.message.clone(),
                attempt,
            })?;
        }
        if fresh && flaw!(self.state, split_key) {
            self.commit(Record::Key {
                table: MESSAGE_KEYS,
                op: key_begin,
            })?;
        }
        if let Some(entry) = self.state.entries.get_mut(&b.message) {
            entry.deadline = deadline;
        }
        Ok(Begun::Token(Token {
            message: b.message,
            epoch: self.run,
            nonce: self.nonce,
            attempt,
        }))
    }

    /// Gives the backend its full time again. Writes nothing.
    pub fn renew(&mut self, token: &Token) -> Result<(), S> {
        self.usable()?;
        let within = self.token_entry(token)?.rec.begin.within_secs;
        let deadline = self.deadline_from_now(within);
        if let Some(entry) = self.state.entries.get_mut(&token.message) {
            entry.deadline = deadline;
        }
        Ok(())
    }

    /// Stores how far the work has got, for whoever looks after a crash.
    pub fn checkpoint(&mut self, token: &Token, bytes: &[u8]) -> Result<(), S> {
        self.usable()?;
        self.token_entry(token)?;
        if bytes.len() > usize::from(self.config.max_checkpoint) {
            return Err(LedgerError::TooLarge);
        }
        self.transition(Record::Checkpoint {
            message: token.message.clone(),
            bytes: bytes.to_vec(),
        })
    }

    /// Records how the effect ended and returns where the entry is now.
    pub fn ended(&mut self, token: &Token, ended: Ended) -> Result<EntryState, S> {
        self.usable()?;
        let message = token.message.clone();
        if flaw!(self.state, accept_stale) && !self.state.entries.contains_key(&message) {
            // The mutant: a late report rewrites a finished entry.
            let state = match ended {
                Ended::Confirmed(_) => EntryState::Done,
                _ => EntryState::InDoubt,
            };
            if let Some(s) = self.state.history.iter_mut().find(|s| s.message == message) {
                s.state = state;
                return Ok(state);
            }
        }
        let entry = self.token_entry(token)?;
        let (attempt, within) = (entry.rec.begin.attempt, entry.rec.begin.confirm_within);
        let at = self.wall();
        let wall = at.map(WallSecs);
        let (how, next) = match ended {
            Ended::Confirmed(c) if flaw!(self.state, split_confirm) => {
                // The mutant: one transition written as two records.
                let how = How::Sent(c.evidence.clone(), None);
                self.transition(Record::Ended {
                    message: message.clone(),
                    how,
                    at,
                })?;
                self.resolve(&message, Resolve::Confirm(c), None)?;
                return Ok(EntryState::Done);
            }
            Ended::Confirmed(c) => (How::Confirmed(c.kind, c.evidence), EntryState::Done),
            Ended::Sent(outcome) => {
                let by = wall
                    .zip(within)
                    .map(|(w, s)| WallSecs(w.0.saturating_add(u64::from(s))));
                (How::Sent(outcome, by), EntryState::Awaiting)
            }
            Ended::Failed { retry, reason } => {
                let requeue = retry && attempt < self.config.max_attempts;
                let next = match requeue {
                    true => EntryState::Rearmed,
                    false => EntryState::Dead,
                };
                (How::Failed { requeue, reason }, next)
            }
            // "It never started" is counted like a retryable failure, or a
            // backend that keeps saying so would use up the attempt counter
            // and leave the entry wedged. The last one is recorded as a final
            // failure, so replay needs no limit to agree.
            Ended::NotStarted(reason) => {
                if attempt < self.config.max_attempts || flaw!(self.state, not_started_never_dies) {
                    (How::NotStarted(reason), EntryState::Rearmed)
                } else {
                    let how = How::Failed {
                        requeue: false,
                        reason,
                    };
                    (how, EntryState::Dead)
                }
            }
            Ended::Unknown(reason) => (How::Unknown(reason), EntryState::InDoubt),
        };
        self.transition(Record::Ended { message, how, at })?;
        Ok(next)
    }

    // ── Deciding ────────────────────────────────────────────────────────────

    /// Decides an entry that is awaiting confirmation or in doubt. With an
    /// event key, a repeat of the same event applies once.
    pub fn resolve(
        &mut self,
        message: &Key,
        resolve: Resolve,
        event: Option<&EventKey>,
    ) -> Result<Resolved, S> {
        self.usable()?;
        if let Some(e) = event {
            match self.state.events.decide(&e.key, &e.fingerprint) {
                KeyBegin::Replay(outcome) => {
                    let (state, had) = read_outcome(&outcome).ok_or(LedgerError::BadRecord)?;
                    return Ok(match had == message.as_bytes() {
                        true => Resolved::AlreadyApplied(state),
                        false => Resolved::Conflict,
                    });
                }
                KeyBegin::Conflict => return Ok(Resolved::Conflict),
                KeyBegin::Fresh | KeyBegin::InProgress(_) => {}
                KeyBegin::Held => return Err(LedgerError::BadRecord),
            }
        }
        // The attempt counter is a byte: refuse a decision that could never
        // take effect. `Confirm` and `Abandon` remain.
        if matches!(resolve, Resolve::Retry(_)) {
            if let Some(e) = self.state.entries.get(message) {
                if e.rec.begin.attempt == u8::MAX {
                    return Err(LedgerError::NotAllowed { state: e.rec.state });
                }
            }
        }
        let next = match &resolve {
            Resolve::Confirm(_) => EntryState::Done,
            Resolve::Retry(_) => EntryState::Rearmed,
            Resolve::Abandon(_) => EntryState::Dead,
        };
        let how = match resolve {
            Resolve::Confirm(c) => Decided::Confirm(c.kind, c.evidence),
            Resolve::Retry(source) => Decided::Retry(source),
            Resolve::Abandon(reason) => Decided::Abandon(reason),
        };
        let at = self.wall();
        let mut record = Record::Resolved {
            message: message.clone(),
            how,
            event: event.map(|e| (e.key.clone(), e.fingerprint)),
            at,
        };
        self.state.check(&record).map_err(refusal)?;
        let done = event.map(|e| Op::Complete {
            key: e.key.clone(),
            fp: e.fingerprint,
            outcome: outcome_of(next, message),
            at,
        });
        if let Some(done) = &done {
            self.state
                .events
                .check(done)
                .map_err(|_| LedgerError::KeyTableFull)?;
        }
        if flaw!(self.state, split_event) {
            // The mutant: the event key in a record of its own.
            if let Record::Resolved { event, .. } = &mut record {
                *event = None;
            }
        }
        // Losing a decision on a re-armed entry would leave the message
        // beginnable, so that one is committed too. A lost decision on an
        // awaiting or doubted entry leaves it awaiting or doubted.
        let rearmed = self
            .state
            .entries
            .get(message)
            .is_some_and(|e| e.rec.state == EntryState::Rearmed);
        self.transition(record)?;
        if rearmed && next.is_terminal() && !flaw!(self.state, no_commit) {
            self.transition(Record::ResolvedCommit {
                message: message.clone(),
            })?;
        }
        if let (true, Some(op)) = (flaw!(self.state, split_event), done) {
            self.commit(Record::Key {
                table: EVENT_KEYS,
                op,
            })?;
        }
        Ok(Resolved::Applied(next))
    }

    // ── Looking after ───────────────────────────────────────────────────────

    /// Puts attempts whose backend took too long into doubt, reports overdue
    /// confirmations, forgets expired keys and compacts when less than a
    /// segment is free.
    pub fn maintain(&mut self) -> Result<Vec<Notice>, S> {
        self.usable()?;
        let mono = self.time.mono();
        let now = self.wall();
        let wall = now.map(WallSecs);
        let lapsed: Vec<Key> = self
            .state
            .entries
            .values()
            .filter(|e| e.deadline.is_some_and(|d| d.is_expired(mono)))
            .map(|e| e.rec.begin.message.clone())
            .collect();
        let mut notices = Vec::new();
        for message in lapsed {
            self.transition(Record::Lapsed {
                message: message.clone(),
            })?;
            notices.push(Notice::WithinPassed(message));
        }
        for e in self.state.entries.values() {
            let overdue = e
                .rec
                .confirm_by
                .zip(wall)
                .is_some_and(|(by, now)| now >= by);
            if overdue && e.rec.state == EntryState::Awaiting {
                notices.push(Notice::ConfirmationOverdue(e.rec.begin.message.clone()));
            }
        }
        for table in [MESSAGE_KEYS, EVENT_KEYS] {
            let held = match table {
                MESSAGE_KEYS => &self.state.keys,
                _ => &self.state.events,
            };
            let ops = held.expire_ops(now, usize::MAX);
            // When each key completed, for the forgotten mark.
            let completed: BTreeMap<Key, Option<u64>> = held
                .snapshot_ops()
                .filter_map(|op| match op {
                    Op::Complete { key, at, .. } => Some((key, at)),
                    _ => None,
                })
                .collect();
            for op in ops {
                let Op::Expire { key } = op else { continue };
                if table == EVENT_KEYS && self.state.decided_a_live_message(&key) {
                    continue;
                }
                let done = match flaw!(self.state, unmarked_forget) {
                    true => None,
                    false => completed.get(&key).copied().flatten(),
                };
                self.commit(Record::ExpireKey { table, key, done })?;
            }
        }
        if self.log.free_bytes() < u64::from(self.geometry.segment_bytes) {
            self.compact_now()?;
        }
        Ok(notices)
    }

    /// Rewrites the log as just the live state. Appends do this on their own
    /// when space runs out.
    pub fn compact(&mut self) -> Result<(), S> {
        self.usable()?;
        self.compact_now()
    }

    fn compact_now(&mut self) -> Result<(), S> {
        let mut plan = Vec::new();
        plan.push(Step::Meta);
        // Holds go before the entries: replaying one here must not move an
        // entry that was re-armed since it was taken.
        for (cause, held) in [
            (HoldReason::Torn, self.state.held_torn),
            (HoldReason::Salvaged, self.state.held_salvaged),
            (HoldReason::MarkReset, self.state.held_reset),
        ] {
            if held {
                plan.push(Step::Hold(cause));
            }
        }
        // Keys before what they guard: `record-log` salvage may keep only the
        // front of a damaged snapshot, and then no entry or history line is
        // ever seen without the key that keeps it from beginning again.
        for (table, held) in [
            (MESSAGE_KEYS, &self.state.keys),
            (EVENT_KEYS, &self.state.events),
        ] {
            plan.extend(held.snapshot_ops().map(|op| Step::Key(table, op)));
        }
        plan.extend(self.state.entries.keys().cloned().map(Step::Entry));
        plan.extend((0..self.state.history.len()).map(Step::History));
        let mut source = Snapshot {
            state: &self.state,
            plan: plan.into_iter(),
        };
        if let Err(e) = self.log.compact(&mut source) {
            self.poisoned = true;
            return Err(damage(e));
        }
        Ok(())
    }

    // ── Looking ─────────────────────────────────────────────────────────────

    /// The entry, live or remembered.
    pub fn get(&self, message: &Key) -> Option<EntryView> {
        match self.state.entries.get(message) {
            Some(e) => Some(e.view()),
            None => self.state.summary(message).map(|s| s.view()),
        }
    }

    /// Every entry, live and remembered: live ones by message, then history
    /// oldest first.
    pub fn entries(&self) -> impl Iterator<Item = EntryView> + '_ {
        let live = self.state.entries.values().map(|e| e.view());
        live.chain(self.state.history.iter().map(|s| s.view()))
    }

    /// Effects handed over and not yet confirmed: soonest `confirm_by` first
    /// (those without one last).
    pub fn awaiting(&self) -> impl Iterator<Item = EntryView> + '_ {
        let mut views: Vec<EntryView> = self
            .entries()
            .filter(|v| v.state == EntryState::Awaiting)
            .collect();
        views.sort_by_key(|v| (v.confirm_by.is_none(), v.confirm_by, v.message.clone()));
        views.into_iter()
    }

    /// Effects nobody can vouch for, in `scope`, by message.
    pub fn in_doubt<'a>(&'a self, scope: &'a Scope) -> impl Iterator<Item = EntryView> + 'a {
        self.entries()
            .filter(move |v| v.state == EntryState::InDoubt && v.scope == *scope)
    }
}

/// The terminal state the message table remembers.
trait Completed {
    fn completed(&self, message: &Key) -> Option<EntryState>;
}

impl Completed for idempotency_store::Table {
    fn completed(&self, message: &Key) -> Option<EntryState> {
        // Any fingerprint answers `Replay` or `Conflict` for a completed key,
        // so the snapshot operation is read directly.
        self.snapshot_ops().find_map(|op| match op {
            Op::Complete { key, outcome, .. } if key == *message => {
                read_outcome(&outcome).map(|(state, _)| state)
            }
            _ => None,
        })
    }
}

/// One record of a snapshot, to be produced.
enum Step {
    Meta,
    Hold(HoldReason),
    Entry(Key),
    History(usize),
    Key(u8, Op),
}

struct Snapshot<'a, I> {
    state: &'a State,
    plan: I,
}

impl<E, I: Iterator<Item = Step>> SnapshotSource<E> for Snapshot<'_, I> {
    fn next(
        &mut self,
        _: &mut dyn RecordReader<E>,
        out: &mut Vec<u8>,
    ) -> core::result::Result<bool, LogError<E>> {
        let Some(step) = self.plan.next() else {
            return Ok(false);
        };
        // Every step names something that exists; a miss means damage.
        let damaged = LogError::BadPosition;
        let record = match step {
            Step::Meta => Record::Meta {
                forgotten: self.state.forgotten,
                nonce: self.state.nonce,
            },
            Step::Hold(cause) => Record::Hold { cause, set: true },
            Step::Entry(message) => {
                let mut rec = self.state.entries.get(&message).ok_or(damaged)?.rec.clone();
                if flaw!(self.state, snapshot_drops_block) {
                    rec.begin.blocks = false;
                }
                if flaw!(self.state, snapshot_drops_checkpoint) {
                    rec.checkpoint.clear();
                }
                Record::Entry(rec)
            }
            Step::History(n) => Record::History(self.state.history.get(n).ok_or(damaged)?.clone()),
            Step::Key(table, op) => Record::Key { table, op },
        };
        *out = record.encode();
        Ok(true)
    }

    fn placed(&mut self, _: Position) {}
}
