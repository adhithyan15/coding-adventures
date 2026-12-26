//! The pure state machine: what the records mean.
//!
//! The state after replay is a function of the records alone. [`State::check`]
//! is the **only** table of legal transitions; the live methods ask it before
//! writing a record and replay asks it again before applying one.
//!
//! ```text
//!   record       from                      to
//!   Began        (none) | Rearmed          Began (attempt + 1)
//!   Checkpoint   Began                     (same)
//!   Ended        Began                     Done | Awaiting | Rearmed | Dead | InDoubt
//!   Resolved     Awaiting, InDoubt         Done | Rearmed | Dead
//!   Resolved     Rearmed (not Retry)       Done | Dead
//!   Lapsed       Began                     InDoubt
//!   Open         every Began               InDoubt
//! ```
//!
//! So every live state leads to a terminal one by a decision: `Began` first
//! lapses into `InDoubt` (the next `delivered`, a passed `within`, or a
//! reopen), and the other three take `Confirm` or `Abandon` directly.
//!
//! Note what is **not** there: no edge from `Awaiting` or `InDoubt` to a new
//! attempt except `Resolved(Retry)`, and no edge to `Done` without a
//! confirmation kind.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use idempotency_store::{Begin as KeyBegin, Key, Note, Op, Outcome, Retention, Table};
use mono_clock::Wait;

use crate::record::{state_byte, state_of, Decided, EntryRec, How, Record, Summary, MESSAGE_KEYS};
use crate::types::{ConfirmKind, EntryState, EntryView, HoldReason, Scope};

/// Test-only switches, each reintroducing one bug. They exist only in this
/// crate's own unit tests: no build a consumer can ask for has them.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Switches {
    pub split_key: bool,
    pub split_confirm: bool,
    pub began_recovers_rearmed: bool,
    pub accept_stale: bool,
    pub salvage: bool,
    pub snapshot_drops_block: bool,
    pub snapshot_drops_checkpoint: bool,
    pub sent_is_done: bool,
    pub split_event: bool,
    pub not_started_never_dies: bool,
    pub rearmed_unresolvable: bool,
    pub no_commit: bool,
    pub ignore_loss: bool,
    pub hold_in_memory: bool,
    pub accept_short_retention: bool,
    pub ignore_published: bool,
    pub unmarked_forget: bool,
    pub evict_by_count: bool,
}

#[cfg(test)]
impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        split_key: false,
        split_confirm: false,
        began_recovers_rearmed: false,
        accept_stale: false,
        salvage: false,
        snapshot_drops_block: false,
        snapshot_drops_checkpoint: false,
        sent_is_done: false,
        split_event: false,
        not_started_never_dies: false,
        rearmed_unresolvable: false,
        no_commit: false,
        ignore_loss: false,
        hold_in_memory: false,
        accept_short_retention: false,
        ignore_published: false,
        unmarked_forget: false,
        evict_by_count: false,
    };
}

/// Whether the test-only switch is on. Without `cfg(test)` there is no switch
/// to read and the answer is the constant `false`.
macro_rules! flaw {
    ($state:expr, $name:ident) => {{
        #[cfg(test)]
        let on = $state.switches.$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}
pub(crate) use flaw;

/// A live (non-terminal) entry: everything durable about it, and how long this
/// run's backend still has.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub rec: EntryRec,
    pub deadline: Option<Wait>,
}

impl Entry {
    pub(crate) fn view(&self) -> EntryView {
        let r = &self.rec;
        EntryView {
            message: r.begin.message.clone(),
            scope: r.begin.scope.clone(),
            state: r.state,
            attempt: r.begin.attempt,
            policy_rev: r.begin.policy_rev,
            retried_by: r.retried_by,
            confirm_by: r.confirm_by,
            confirmation: None,
            reason: r.reason.clone(),
            meta: r.begin.meta.clone(),
            checkpoint: r.checkpoint.clone(),
        }
    }
}

impl Summary {
    pub(crate) fn view(&self) -> EntryView {
        EntryView {
            message: self.message.clone(),
            scope: self.scope.clone(),
            state: self.state,
            attempt: self.attempt,
            policy_rev: self.policy_rev,
            retried_by: None,
            confirm_by: None,
            confirmation: self.confirmation,
            reason: self.reason.clone(),
            meta: self.meta.clone(),
            checkpoint: Vec::new(),
        }
    }
}

/// Why a record is not legal here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Illegal {
    NotFound,
    State(EntryState),
    Bad,
}

/// Everything the records say.
pub(crate) struct State {
    pub entries: BTreeMap<Key, Entry>,
    pub history: VecDeque<Summary>,
    /// Message keys: in progress while live, completed when terminal.
    pub keys: Table,
    /// Confirmation event keys.
    pub events: Table,
    /// The forgotten mark: the latest completion time of any message key that
    /// has been forgotten. A completion is never before its publication, so a
    /// forgotten message was published at or before this. Only forgetting
    /// raises it (no clock reading does) and only a person lowers it.
    pub forgotten: Option<u64>,
    /// The latest run's nonce; 0 if there has been none.
    pub nonce: u64,
    /// Which holds nobody has cleared yet.
    pub held_torn: bool,
    pub held_salvaged: bool,
    pub held_reset: bool,
    history_cap: usize,
    #[cfg(test)]
    pub switches: Switches,
}

/// An outcome: the state reached, and (for an event) the message it was for.
pub(crate) fn outcome_of(state: EntryState, message: &Key) -> Outcome {
    let mut bytes = Vec::new();
    bytes.push(state_byte(state));
    bytes.extend_from_slice(message.as_bytes());
    // At most 65 bytes, within the limit.
    Outcome::new(&bytes).unwrap_or_else(Outcome::empty)
}

pub(crate) fn read_outcome(outcome: &Outcome) -> Option<(EntryState, &[u8])> {
    let (first, rest) = outcome.as_bytes().split_first()?;
    Some((state_of(*first)?, rest))
}

/// What a message's table entry says while it is live.
pub(crate) fn note() -> Note {
    Note::empty()
}

impl State {
    pub(crate) fn new(retention: Retention, history: u16) -> Self {
        State {
            entries: BTreeMap::new(),
            history: VecDeque::new(),
            keys: Table::new(retention),
            events: Table::new(retention),
            forgotten: None,
            nonce: 0,
            held_torn: false,
            held_salvaged: false,
            held_reset: false,
            history_cap: usize::from(history),
            #[cfg(test)]
            switches: Switches::SOUND,
        }
    }

    /// The most severe hold not yet cleared.
    pub(crate) fn held(&self) -> Option<HoldReason> {
        [
            (self.held_salvaged, HoldReason::Salvaged),
            (self.held_reset, HoldReason::MarkReset),
            (self.held_torn, HoldReason::Torn),
        ]
        .into_iter()
        .find_map(|(held, reason)| held.then_some(reason))
    }

    /// Whether the event `key` decided a message that is still live. Such a
    /// key is kept: forgotten, a repeat of the event would decide again.
    pub(crate) fn decided_a_live_message(&self, key: &Key) -> bool {
        self.events.snapshot_ops().any(|op| match op {
            Op::Complete {
                key: had, outcome, ..
            } if had == *key => read_outcome(&outcome)
                .and_then(|(_, message)| Key::new(message))
                .is_some_and(|message| self.entries.contains_key(&message)),
            _ => false,
        })
    }

    pub(crate) fn summary(&self, message: &Key) -> Option<&Summary> {
        self.history.iter().rev().find(|s| s.message == *message)
    }

    /// The live entry, or why there is none.
    pub(crate) fn live(&self, message: &Key) -> Result<&Entry, Illegal> {
        self.entries
            .get(message)
            .ok_or_else(|| match self.summary(message) {
                Some(s) => Illegal::State(s.state),
                None => Illegal::NotFound,
            })
    }

    fn in_state(&self, message: &Key, allowed: &[EntryState]) -> Result<&Entry, Illegal> {
        let entry = self.live(message)?;
        match allowed.contains(&entry.rec.state) {
            true => Ok(entry),
            false => Err(Illegal::State(entry.rec.state)),
        }
    }

    /// The message whose doubt stops `scope`, if one does.
    pub(crate) fn blocker(&self, scope: &Scope) -> Option<&Key> {
        self.entries
            .values()
            .find(|e| {
                e.rec.state == EntryState::InDoubt
                    && e.rec.begin.blocks
                    && e.rec.begin.scope == *scope
            })
            .map(|e| &e.rec.begin.message)
    }

    fn table(&self, which: u8) -> &Table {
        match which {
            MESSAGE_KEYS => &self.keys,
            _ => &self.events,
        }
    }

    fn table_mut(&mut self, which: u8) -> &mut Table {
        match which {
            MESSAGE_KEYS => &mut self.keys,
            _ => &mut self.events,
        }
    }

    /// Whether `record` may be applied now.
    pub(crate) fn check(&self, record: &Record) -> Result<(), Illegal> {
        use EntryState::*;
        let ok = |found: Result<&Entry, Illegal>| found.map(|_| ());
        let need = |fine: bool| match fine {
            true => Ok(()),
            false => Err(Illegal::Bad),
        };
        match record {
            Record::Open { .. } | Record::MarkReset => Ok(()),
            Record::Began(a) => match self.entries.get(&a.message) {
                None => need(a.attempt == 1 && !self.keys.contains(&a.message)),
                Some(e) => {
                    let e = ok(self.in_state(&e.rec.begin.message, &[Rearmed])).map(|()| e)?;
                    need(
                        e.rec.begin.fp == a.fp
                            && a.attempt == e.rec.begin.attempt.saturating_add(1),
                    )
                }
            },
            Record::Checkpoint { message, .. } | Record::Lapsed { message } => {
                ok(self.in_state(message, &[Began]))
            }
            Record::Ended { message, .. } => ok(self.in_state(message, &[Began])),
            Record::Resolved {
                message,
                how,
                event,
                ..
            } => {
                // A re-armed entry may still be ended by a decision, or
                // nobody could ever remove it once nothing redelivers it.
                let rearmed =
                    !matches!(how, Decided::Retry(_)) && !flaw!(self, rearmed_unresolvable);
                let allowed: &[EntryState] = match rearmed {
                    true => &[Awaiting, InDoubt, Rearmed],
                    false => &[Awaiting, InDoubt],
                };
                self.in_state(message, allowed)?;
                need(event.as_ref().is_none_or(|(k, _)| !self.events.contains(k)))
            }
            Record::ExpireKey { table, key, .. } => need(
                self.table(*table)
                    .check(&Op::Expire { key: key.clone() })
                    .is_ok(),
            ),
            Record::Entry(e) => need(
                !e.state.is_terminal()
                    && e.begin.attempt >= 1
                    && !self.entries.contains_key(&e.begin.message),
            ),
            Record::Meta { .. } => need(self.entries.is_empty() && self.history.is_empty()),
            Record::Key { table, op } => {
                let key = match op {
                    Op::Begin { key, .. } | Op::Complete { key, .. } => key,
                    // Nothing else is ever written for these tables.
                    Op::Abandon { .. }
                    | Op::Expire { .. }
                    | Op::Commit { .. }
                    | Op::Hold { .. } => return Err(Illegal::Bad),
                };
                need(!self.table(*table).contains(key))
            }
            Record::History(s) => need(s.state.is_terminal()),
            Record::Hold { .. } => Ok(()),
            Record::BeganCommit { message, attempt } => need(
                self.entries
                    .get(message)
                    .is_some_and(|e| e.rec.state == Began && e.rec.begin.attempt == *attempt),
            ),
            // The decision before it ended the entry.
            Record::ResolvedCommit { message } => {
                need(!self.entries.contains_key(message) && self.keys.contains(message))
            }
        }
    }

    /// Applies `record`, or changes nothing.
    pub(crate) fn apply(&mut self, record: Record) -> Result<(), Illegal> {
        use EntryState::*;
        self.check(&record)?;
        match record {
            Record::Open { nonce } => {
                self.nonce = nonce;
                let to = match flaw!(self, began_recovers_rearmed) {
                    true => Rearmed,
                    false => InDoubt,
                };
                for e in self.entries.values_mut() {
                    e.deadline = None;
                    if e.rec.state == Began {
                        e.rec.state = to;
                    }
                }
            }
            Record::Began(a) => {
                if !self.entries.contains_key(&a.message) && !flaw!(self, split_key) {
                    let begin = Op::Begin {
                        key: a.message.clone(),
                        fp: a.fp,
                        note: note(),
                    };
                    self.keys.replay(&begin).map_err(|_| Illegal::Bad)?;
                }
                let earlier = self.entries.get(&a.message);
                let retried_by = earlier.and_then(|e| e.rec.retried_by);
                let mut a = a;
                a.published = a.published.max(earlier.and_then(|e| e.rec.begin.published));
                let rec = EntryRec {
                    state: Began,
                    retried_by,
                    confirm_by: None,
                    reason: Outcome::empty(),
                    checkpoint: Vec::new(),
                    begin: a,
                };
                self.insert(rec);
            }
            Record::Checkpoint { message, bytes } => {
                self.change(&message, |e| e.checkpoint = bytes)
            }
            Record::Ended { message, how, at } => match how {
                How::Confirmed(kind, evidence) => {
                    self.finish(&message, Done, Some(kind), evidence, at)?;
                }
                How::Sent(outcome, _) if flaw!(self, sent_is_done) => {
                    self.finish(&message, Done, None, outcome, at)?;
                }
                How::Sent(outcome, confirm_by) => self.change(&message, |e| {
                    e.state = Awaiting;
                    e.confirm_by = confirm_by;
                    e.reason = outcome;
                }),
                How::Failed {
                    requeue: false,
                    reason,
                } => self.finish(&message, Dead, None, reason, at)?,
                How::Failed { reason, .. } | How::NotStarted(reason) => {
                    self.change(&message, |e| {
                        e.state = Rearmed;
                        e.reason = reason;
                    })
                }
                How::Unknown(reason) => self.change(&message, |e| {
                    e.state = InDoubt;
                    e.reason = reason;
                }),
            },
            Record::Resolved {
                message,
                how,
                event,
                at,
            } => {
                let next = match &how {
                    Decided::Confirm(..) => Done,
                    Decided::Retry(_) => Rearmed,
                    Decided::Abandon(_) => Dead,
                };
                if let Some((key, fp)) = event {
                    let done = Op::Complete {
                        key,
                        fp,
                        outcome: outcome_of(next, &message),
                        at,
                    };
                    self.events.replay(&done).map_err(|_| Illegal::Bad)?;
                }
                match how {
                    Decided::Confirm(kind, evidence) => {
                        self.finish(&message, Done, Some(kind), evidence, at)?;
                    }
                    Decided::Abandon(reason) => self.finish(&message, Dead, None, reason, at)?,
                    Decided::Retry(source) => self.change(&message, |e| {
                        e.state = Rearmed;
                        e.retried_by = Some(source);
                        e.confirm_by = None;
                    }),
                }
            }
            Record::Lapsed { message } => self.change(&message, |e| e.state = InDoubt),
            Record::ExpireKey { table, key, done } => {
                if table == MESSAGE_KEYS {
                    // `None` sorts below every time.
                    self.forgotten = self.forgotten.max(done);
                }
                self.table_mut(table)
                    .replay(&Op::Expire { key })
                    .map_err(|_| Illegal::Bad)?;
            }
            Record::Entry(rec) => self.insert(rec),
            Record::Meta { forgotten, nonce } => {
                self.forgotten = forgotten;
                self.nonce = nonce;
            }
            Record::MarkReset => self.forgotten = None,
            Record::Key { table, op } => {
                self.table_mut(table)
                    .replay(&op)
                    .map_err(|_| Illegal::Bad)?;
            }
            Record::History(s) => self.remember(s),
            Record::BeganCommit { .. } | Record::ResolvedCommit { .. } => {}
            Record::Hold { cause, set } => {
                match cause {
                    HoldReason::Torn => self.held_torn = set,
                    HoldReason::Salvaged => self.held_salvaged = set,
                    HoldReason::MarkReset => self.held_reset = set,
                }
                if set {
                    // Whatever was lost may have been about any of these.
                    for e in self.entries.values_mut() {
                        if matches!(e.rec.state, Began | Rearmed) {
                            e.rec.state = InDoubt;
                            e.rec.confirm_by = None;
                            e.deadline = None;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Every live entry must hold its message key: the two are written in one
    /// record, so anything else is damage.
    pub(crate) fn consistent(&self) -> bool {
        self.entries.values().all(|e| {
            self.keys.decide(&e.rec.begin.message, &e.rec.begin.fp) == KeyBegin::InProgress(note())
        })
    }

    fn insert(&mut self, rec: EntryRec) {
        let entry = Entry {
            rec,
            deadline: None,
        };
        self.entries.insert(entry.rec.begin.message.clone(), entry);
    }

    fn change(&mut self, message: &Key, edit: impl FnOnce(&mut EntryRec)) {
        if let Some(entry) = self.entries.get_mut(message) {
            edit(&mut entry.rec);
            if entry.rec.state != EntryState::Began {
                entry.deadline = None;
            }
        }
    }

    /// Ends an entry and completes its message key in the same step.
    fn finish(
        &mut self,
        message: &Key,
        state: EntryState,
        confirmation: Option<ConfirmKind>,
        reason: Outcome,
        at: Option<u64>,
    ) -> Result<(), Illegal> {
        let entry = self.entries.remove(message).ok_or(Illegal::NotFound)?;
        let a = entry.rec.begin;
        // Never before the publication: a clock that was behind at the end
        // must not make the key old enough to forget while the message could
        // still be taken for new.
        let at = match flaw!(self, ignore_published) {
            true => at,
            false => at.max(a.published),
        };
        let done = Op::Complete {
            key: a.message.clone(),
            fp: a.fp,
            outcome: outcome_of(state, &a.message),
            at,
        };
        self.keys.replay(&done).map_err(|_| Illegal::Bad)?;
        self.remember(Summary {
            message: a.message,
            scope: a.scope,
            state,
            attempt: a.attempt,
            policy_rev: a.policy_rev,
            confirmation,
            reason,
            meta: a.meta,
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
