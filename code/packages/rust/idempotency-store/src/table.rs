//! The pure state machine.
//!
//! A [`Table`] holds at most `max_entries` entries. Each is either *in
//! progress* or *completed*:
//!
//! ```text
//!             Begin                    Complete
//!   (absent) ───────▶ in progress ───────────────▶ completed
//!      ▲  ▲               │                            │
//!      │  └── Abandon ────┘                            │
//!      └────────────────────────────── Expire ─────────┘
//!   (absent) ─────────────── Complete ───────────▶ completed
//! ```
//!
//! Every change is an [`Op`]. Applying the same ops in the same order always
//! gives the same table, which is what makes a log of ops a faithful copy of
//! it. Nothing here reads a clock: even expiry is an op, chosen with
//! [`Table::expire_ops`] and then applied like any other.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::codec;
use crate::types::{Begin, Fingerprint, HoldCause, Key, Note, Outcome};

/// How many entries are kept, and for how long.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Retention {
    /// Hard limit on entries of both kinds. A full table refuses new ones.
    pub max_entries: u32,
    /// Completed entries beyond this many are offered for expiry, oldest first.
    pub max_completed: u32,
    /// Completed entries older than this many seconds are offered for expiry.
    pub max_age: Option<u64>,
    /// No completed entry younger than this many seconds is ever offered for
    /// expiry, whatever the counts say. An age that cannot be known (no
    /// clock, no time on the entry, a clock that went backwards) counts as
    /// young. A table that fills this way refuses new entries with `Full`, so
    /// size `max_entries` for the peak: at least the most completions expected
    /// within `min_age` seconds plus the most requests in progress at once.
    pub min_age: Option<u64>,
}

/// One change to a table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Op {
    /// A new request is being worked on.
    Begin {
        /// Its name.
        key: Key,
        /// Its digest.
        fp: Fingerprint,
        /// The caller's handle to the work.
        note: Note,
    },
    /// The work is done (also the one-record form of "began and did it").
    Complete {
        /// Its name.
        key: Key,
        /// Its digest.
        fp: Fingerprint,
        /// How it ended.
        outcome: Outcome,
        /// When, in seconds from a source that survives restarts.
        at: Option<u64>,
    },
    /// Forget a request that is in progress: it had no effect.
    Abandon {
        /// Its name.
        key: Key,
    },
    /// Forget a completed request.
    Expire {
        /// Its name.
        key: Key,
    },
    /// Changes nothing. [`crate::Store`] writes it after a `Begin` or a first
    /// `Complete`, so that the entry is never the last record of its log.
    Commit {
        /// Its name.
        key: Key,
    },
    /// Records may have been lost: while held, no absent key is `Fresh`.
    Hold {
        /// Which loss it answers. The two are held and released separately.
        cause: HoldCause,
        /// Take the hold, or (a person having looked) release it.
        set: bool,
    },
}

/// Why an op cannot be applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdemError {
    /// `max_entries` entries are live.
    Full,
    /// `Begin` of a key that has an entry.
    Exists,
    /// No such key.
    Unknown,
    /// The entry is completed.
    AlreadyCompleted,
    /// The entry is still in progress.
    NotCompleted,
    /// The entry belongs to a different request.
    FingerprintMismatch,
    /// `Begin` of an absent key while the table is held.
    Held,
}

/// Test-only switches, each reintroducing one bug. Production always uses
/// [`Switches::SOUND`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Switches {
    pub compare_fingerprint: bool,
    pub in_progress_never_expires: bool,
    pub ops_only_state: bool,
    pub refuse_when_full: bool,
    pub record_begin: bool,
    pub commit: bool,
    pub honour_loss: bool,
}

impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        compare_fingerprint: true,
        in_progress_never_expires: true,
        ops_only_state: true,
        refuse_when_full: true,
        record_begin: true,
        commit: true,
        honour_loss: true,
    };
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum State {
    InProgress(Note),
    /// `seq` orders completions: the smaller, the older.
    Done {
        outcome: Outcome,
        at: Option<u64>,
        seq: u64,
    },
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Entry {
    fp: Fingerprint,
    state: State,
}

/// Requests seen, and how they ended.
#[derive(Clone, Debug)]
pub struct Table {
    retention: Retention,
    entries: BTreeMap<Key, Entry>,
    /// Completed keys, oldest first.
    order: BTreeMap<u64, Key>,
    next_seq: u64,
    /// Records may be missing: an absent key proves nothing.
    held_torn: bool,
    held_salvaged: bool,
    pub(crate) switches: Switches,
    /// Only the `ops_only_state` mutant reads this.
    decisions: core::cell::Cell<u64>,
}

impl Table {
    /// An empty table.
    pub fn new(retention: Retention) -> Self {
        Table {
            retention,
            entries: BTreeMap::new(),
            order: BTreeMap::new(),
            next_seq: 0,
            held_torn: false,
            held_salvaged: false,
            switches: Switches::SOUND,
            decisions: core::cell::Cell::new(0),
        }
    }

    /// The limits in force.
    pub fn retention(&self) -> Retention {
        self.retention
    }

    /// Whether `key` has an entry.
    pub fn contains(&self, key: &Key) -> bool {
        self.entries.contains_key(key)
    }

    /// Entries of both kinds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// No entries at all.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Why records may be missing, the worst cause first; `None` if nothing
    /// is held. While held, absent keys answer [`Begin::Held`].
    pub fn held(&self) -> Option<HoldCause> {
        if self.held_salvaged {
            Some(HoldCause::Salvaged)
        } else if self.held_torn {
            Some(HoldCause::Torn)
        } else {
            None
        }
    }

    fn holds(&self, cause: HoldCause) -> bool {
        match cause {
            HoldCause::Torn => self.held_torn,
            HoldCause::Salvaged => self.held_salvaged,
        }
    }

    /// What a request under `key` with digest `fp` means. Changes nothing.
    pub fn decide(&self, key: &Key, fp: &Fingerprint) -> Begin {
        self.decisions.set(self.decisions.get().wrapping_add(1));
        match self.entries.get(key) {
            None if self.held().is_some() => Begin::Held,
            None => Begin::Fresh,
            Some(e) if self.switches.compare_fingerprint && e.fp != *fp => Begin::Conflict,
            Some(Entry {
                state: State::InProgress(note),
                ..
            }) => Begin::InProgress(note.clone()),
            Some(Entry {
                state: State::Done { outcome, .. },
                ..
            }) => Begin::Replay(outcome.clone()),
        }
    }

    /// Whether `op` is exactly what is already there, so need not be recorded.
    pub(crate) fn is_noop(&self, op: &Op) -> bool {
        match op {
            Op::Complete {
                key, fp, outcome, ..
            } => matches!(
                self.entries.get(key),
                Some(Entry { fp: had, state: State::Done { outcome: old, .. } })
                    if had == fp && old == outcome
            ),
            Op::Hold { cause, set } => *set == self.holds(*cause),
            _ => false,
        }
    }

    /// Whether [`apply`](Self::apply) would succeed.
    pub fn check(&self, op: &Op) -> Result<(), IdemError> {
        let room = !self.switches.refuse_when_full
            || (self.entries.len() as u64) < u64::from(self.retention.max_entries);
        self.check_state(op)?;
        match op {
            // Not in `check_state`: recovery replays what was written, whatever
            // the hold says now.
            Op::Begin { .. } if self.held().is_some() => Err(IdemError::Held),
            Op::Begin { .. } if !room => Err(IdemError::Full),
            Op::Complete { key, .. } if !room && !self.entries.contains_key(key) => {
                Err(IdemError::Full)
            }
            _ => Ok(()),
        }
    }

    /// Legality apart from capacity.
    fn check_state(&self, op: &Op) -> Result<(), IdemError> {
        match op {
            Op::Begin { key, .. } => match self.entries.contains_key(key) {
                true => Err(IdemError::Exists),
                false => Ok(()),
            },
            Op::Complete {
                key, fp, outcome, ..
            } => match self.entries.get(key) {
                None => Ok(()),
                Some(e) if e.fp != *fp => Err(IdemError::FingerprintMismatch),
                Some(Entry {
                    state: State::InProgress(_),
                    ..
                }) => Ok(()),
                Some(Entry {
                    state: State::Done { outcome: old, .. },
                    ..
                }) if old == outcome => Ok(()),
                Some(_) => Err(IdemError::AlreadyCompleted),
            },
            Op::Abandon { key } => match self.entries.get(key) {
                None => Err(IdemError::Unknown),
                Some(Entry {
                    state: State::Done { .. },
                    ..
                }) => Err(IdemError::AlreadyCompleted),
                Some(_) => Ok(()),
            },
            Op::Expire { key } => match self.entries.get(key) {
                None => Err(IdemError::Unknown),
                Some(Entry {
                    state: State::InProgress(_),
                    ..
                }) if self.switches.in_progress_never_expires => Err(IdemError::NotCompleted),
                Some(_) => Ok(()),
            },
            Op::Commit { key } => match self.entries.contains_key(key) {
                true => Ok(()),
                false => Err(IdemError::Unknown),
            },
            Op::Hold { .. } => Ok(()),
        }
    }

    /// Makes the change, or changes nothing and says why.
    pub fn apply(&mut self, op: &Op) -> Result<(), IdemError> {
        self.check(op)?;
        // The `refuse_when_full` mutant "makes room" by dropping whatever
        // sorts first, in progress or not.
        if !self.switches.refuse_when_full
            && self.entries.len() as u64 >= u64::from(self.retention.max_entries)
        {
            if let Some((key, _)) = self.entries.pop_first() {
                self.order.retain(|_, k| *k != key);
            }
        }
        self.change(op);
        Ok(())
    }

    /// [`apply`](Self::apply) for recovery: capacity is not enforced, so that
    /// lowering `max_entries` between runs cannot make an acknowledged entry
    /// unreadable.
    pub fn replay(&mut self, op: &Op) -> Result<(), IdemError> {
        self.check_state(op)?;
        self.change(op);
        Ok(())
    }

    fn change(&mut self, op: &Op) {
        match op {
            Op::Begin { key, fp, note } => {
                let entry = Entry {
                    fp: *fp,
                    state: State::InProgress(note.clone()),
                };
                self.entries.insert(key.clone(), entry);
            }
            Op::Complete {
                key,
                fp,
                outcome,
                at,
            } => {
                if self.is_noop(op) {
                    return;
                }
                let at = match self.switches.ops_only_state {
                    true => *at,
                    false => Some(self.decisions.get()),
                };
                let seq = self.next_seq;
                // 2^64 completions cannot happen; wrapping keeps this total.
                self.next_seq = seq.wrapping_add(1);
                let entry = Entry {
                    fp: *fp,
                    state: State::Done {
                        outcome: outcome.clone(),
                        at,
                        seq,
                    },
                };
                self.order.insert(seq, key.clone());
                self.entries.insert(key.clone(), entry);
            }
            Op::Abandon { key } | Op::Expire { key } => {
                if let Some(Entry {
                    state: State::Done { seq, .. },
                    ..
                }) = self.entries.remove(key)
                {
                    self.order.remove(&seq);
                }
            }
            Op::Commit { .. } => {}
            Op::Hold { cause, set } => match cause {
                HoldCause::Torn => self.held_torn = *set,
                HoldCause::Salvaged => self.held_salvaged = *set,
            },
        }
    }

    /// The `Expire` ops retention asks for at time `now`, at most `limit`.
    ///
    /// Oldest completion first: everything beyond `max_completed`, then
    /// anything older than `max_age`, but never anything younger than
    /// `min_age`. With `now = None` (no trustworthy clock)
    /// only counts apply. A `now` earlier than an entry's time expires nothing.
    pub fn expire_ops(&self, now: Option<u64>, limit: usize) -> Vec<Op> {
        let excess = self
            .order
            .len()
            .saturating_sub(self.retention.max_completed as usize);
        let mut ops = Vec::new();
        for (i, key) in self.order.values().enumerate() {
            if ops.len() >= limit {
                break;
            }
            let aged = match (self.entries.get(key), now, self.retention.max_age) {
                (
                    Some(Entry {
                        state: State::Done { at: Some(at), .. },
                        ..
                    }),
                    Some(now),
                    Some(max),
                ) => now.checked_sub(*at).is_some_and(|age| age > max),
                _ => false,
            };
            let young = self.retention.min_age.is_some_and(|min| {
                let age = match self.entries.get(key) {
                    Some(Entry {
                        state: State::Done { at: Some(at), .. },
                        ..
                    }) => now.and_then(|now| now.checked_sub(*at)),
                    _ => None,
                };
                age.is_none_or(|age| age < min)
            });
            if (i < excess || aged) && !young {
                ops.push(Op::Expire { key: key.clone() });
            }
        }
        if !self.switches.in_progress_never_expires && self.retention.max_age.is_some() {
            for (key, e) in &self.entries {
                if matches!(e.state, State::InProgress(_)) && ops.len() < limit {
                    ops.push(Op::Expire { key: key.clone() });
                }
            }
        }
        ops
    }

    /// Ops that rebuild this table from nothing: the hold if there is one,
    /// entries in progress, then completed ones oldest first, so that age
    /// order survives.
    pub fn snapshot_ops(&self) -> impl Iterator<Item = Op> + '_ {
        let open = self.entries.iter().filter_map(|(key, e)| match &e.state {
            State::InProgress(note) => Some(Op::Begin {
                key: key.clone(),
                fp: e.fp,
                note: note.clone(),
            }),
            State::Done { .. } => None,
        });
        let done = self.order.values().filter_map(|key| {
            let e = self.entries.get(key)?;
            match &e.state {
                State::Done { outcome, at, .. } => Some(Op::Complete {
                    key: key.clone(),
                    fp: e.fp,
                    outcome: outcome.clone(),
                    at: *at,
                }),
                State::InProgress(_) => None,
            }
        });
        let holds = [HoldCause::Torn, HoldCause::Salvaged]
            .into_iter()
            .filter(|&cause| self.holds(cause))
            .map(|cause| Op::Hold { cause, set: true });
        holds.chain(open).chain(done)
    }

    /// Encoded length of the largest record each entry can come to need in a
    /// snapshot, after `op`: an entry in progress is counted as if completed
    /// with a full outcome, so that completing it never needs new room.
    pub(crate) fn worst_lengths<'a>(
        &'a self,
        op: Option<&'a Op>,
    ) -> impl Iterator<Item = usize> + 'a {
        let touched = op.and_then(|op| match op {
            Op::Begin { key, .. }
            | Op::Complete { key, .. }
            | Op::Abandon { key }
            | Op::Expire { key } => Some(key),
            Op::Commit { .. } | Op::Hold { .. } => None,
        });
        let kept = self
            .entries
            .iter()
            .filter(move |(key, _)| Some(*key) != touched)
            .map(|(key, e)| match &e.state {
                State::InProgress(_) => codec::complete_len(key, Outcome::MAX, true),
                State::Done { outcome, at, .. } => {
                    codec::complete_len(key, outcome.as_bytes().len(), at.is_some())
                }
            });
        let added = op.and_then(|op| match op {
            Op::Begin { key, .. } => Some(codec::complete_len(key, Outcome::MAX, true)),
            Op::Complete {
                key, outcome, at, ..
            } => Some(codec::complete_len(
                key,
                outcome.as_bytes().len(),
                at.is_some(),
            )),
            _ => None,
        });
        kept.chain(added)
    }
}
