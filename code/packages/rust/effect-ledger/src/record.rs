//! The byte form of every transition.
//!
//! `version u8 = 1 | type u8 | body`, little-endian, variable fields length
//! prefixed, **strict**: nothing may be left over, every length is bounded by
//! the bytes present, and an unknown type or version is an error, never
//! skipped. One record is one transition.

use alloc::vec::Vec;

use idempotency_store::{decode_op, encode_op, Fingerprint, Key, Op, Outcome};

use crate::types::{ConfirmKind, EntryState, HoldReason, Scope, Source, WallSecs};

const VERSION: u8 = 1;

/// Which of the two idempotency tables.
pub(crate) const MESSAGE_KEYS: u8 = 0;
/// The table of confirmation event keys.
pub(crate) const EVENT_KEYS: u8 = 1;
/// The encoded length of a hold.
pub(crate) const HOLD: usize = 4;

/// How an attempt ended. `Failed` records the decision already taken, so that
/// replay does not depend on `max_attempts`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum How {
    Confirmed(ConfirmKind, Outcome),
    Sent(Outcome, Option<WallSecs>),
    Failed { requeue: bool, reason: Outcome },
    NotStarted(Outcome),
    Unknown(Outcome),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Decided {
    Confirm(ConfirmKind, Outcome),
    Retry(Source),
    Abandon(Outcome),
}

/// What is recorded before an attempt, and again in a snapshot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Attempt {
    pub message: Key,
    pub fp: Fingerprint,
    pub scope: Scope,
    pub blocks: bool,
    pub attempt: u8,
    pub policy_rev: u64,
    pub within_secs: Option<u32>,
    pub confirm_within: Option<u32>,
    pub meta: Vec<u8>,
    /// When the message was first published, as the latest caller said. Never
    /// lower on a later attempt.
    pub published: Option<u64>,
    /// The nonce of the run that began it.
    pub nonce: u64,
}

/// A whole live entry, in a snapshot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct EntryRec {
    pub begin: Attempt,
    pub state: EntryState,
    pub retried_by: Option<Source>,
    pub confirm_by: Option<WallSecs>,
    pub reason: Outcome,
    pub checkpoint: Vec<u8>,
}

/// What is remembered of a terminal entry.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Summary {
    pub message: Key,
    pub scope: Scope,
    pub state: EntryState,
    pub attempt: u8,
    pub policy_rev: u64,
    pub confirmation: Option<ConfirmKind>,
    pub reason: Outcome,
    pub meta: Vec<u8>,
}

/// One record. `at` is the wall clock's reading at a transition that may
/// complete a key.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Record {
    /// The first record of a run. Its sequence number and its nonce name the
    /// run.
    Open {
        nonce: u64,
    },
    Began(Attempt),
    Checkpoint {
        message: Key,
        bytes: Vec<u8>,
    },
    Ended {
        message: Key,
        how: How,
        at: Option<u64>,
    },
    Resolved {
        message: Key,
        how: Decided,
        event: Option<(Key, Fingerprint)>,
        at: Option<u64>,
    },
    Lapsed {
        message: Key,
    },
    ExpireKey {
        table: u8,
        key: Key,
        /// When the forgotten key completed. For a message key this raises the
        /// forgotten mark (see [`crate::state::State::forgotten`]).
        done: Option<u64>,
    },
    Entry(EntryRec),
    Meta {
        forgotten: Option<u64>,
        /// The latest run's nonce; 0 if there has been none.
        nonce: u64,
    },
    Key {
        table: u8,
        op: Op,
    },
    History(Summary),
    /// Records may have been lost, or the forgotten mark was reset. Taking a
    /// hold puts every `Began` and `Rearmed` entry in doubt. Also in a
    /// snapshot.
    Hold {
        cause: HoldReason,
        set: bool,
    },
    /// A person lowered the forgotten mark to nothing. Written only under a
    /// [`HoldReason::MarkReset`] hold.
    MarkReset,
    /// Changes nothing. Follows `Began` in an append of its own, so that
    /// `Began` is never the last record when its token is handed out.
    BeganCommit {
        message: Key,
        attempt: u8,
    },
    /// The same for a decision on a re-armed entry.
    ResolvedCommit {
        message: Key,
    },
}

impl Record {
    /// Snapshot records appear only in a snapshot, and no others do.
    pub(crate) fn is_snapshot(&self) -> bool {
        matches!(
            self,
            Record::Entry(_) | Record::Meta { .. } | Record::Key { .. } | Record::History(_)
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
    fn opt32(&mut self, v: Option<u32>) {
        self.u8(u8::from(v.is_some()));
        if let Some(v) = v {
            self.u32(v);
        }
    }
    fn opt64(&mut self, v: Option<u64>) {
        self.u8(u8::from(v.is_some()));
        if let Some(v) = v {
            self.u64(v);
        }
    }
    /// A field of at most 255 bytes (lane and key).
    fn short(&mut self, v: &[u8]) {
        self.u8(v.len() as u8);
        self.0.extend_from_slice(v);
    }
    /// A field of at most 65,535 bytes.
    fn medium(&mut self, v: &[u8]) {
        self.u16(v.len() as u16);
        self.0.extend_from_slice(v);
    }
}

pub(crate) fn state_byte(state: EntryState) -> u8 {
    match state {
        EntryState::Began => 0,
        EntryState::Awaiting => 1,
        EntryState::InDoubt => 2,
        EntryState::Rearmed => 3,
        EntryState::Done => 4,
        EntryState::Dead => 5,
    }
}

pub(crate) fn state_of(code: u8) -> Option<EntryState> {
    [
        EntryState::Began,
        EntryState::Awaiting,
        EntryState::InDoubt,
        EntryState::Rearmed,
        EntryState::Done,
        EntryState::Dead,
    ]
    .get(usize::from(code))
    .copied()
}

fn kind_code(kind: ConfirmKind) -> u8 {
    match kind {
        ConfirmKind::Device => 0,
        ConfirmKind::Person => 1,
        ConfirmKind::Observation => 2,
        ConfirmKind::Assumed => 3,
    }
}

fn source_code(source: Source) -> u8 {
    match source {
        Source::Person => 0,
        Source::Policy => 1,
    }
}

impl Writer<'_> {
    fn attempt(&mut self, a: &Attempt) {
        self.short(a.message.as_bytes());
        self.0.extend_from_slice(&a.fp.0);
        self.short(a.scope.as_bytes());
        self.u8(u8::from(a.blocks));
        self.u8(a.attempt);
        self.u64(a.policy_rev);
        self.opt32(a.within_secs);
        self.opt32(a.confirm_within);
        self.medium(&a.meta);
        self.opt64(a.published);
        self.u64(a.nonce);
    }
}

impl Record {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = Writer(&mut out);
        w.u8(VERSION);
        match self {
            Record::Open { nonce } => {
                w.u8(1);
                w.u64(*nonce);
            }
            Record::Began(a) => {
                w.u8(2);
                w.attempt(a);
            }
            Record::Checkpoint { message, bytes } => {
                w.u8(3);
                w.short(message.as_bytes());
                w.medium(bytes);
            }
            Record::Ended { message, how, at } => {
                w.u8(4);
                w.short(message.as_bytes());
                match how {
                    How::Confirmed(kind, evidence) => {
                        w.u8(0);
                        w.u8(kind_code(*kind));
                        w.medium(evidence.as_bytes());
                    }
                    How::Sent(outcome, confirm_by) => {
                        w.u8(1);
                        w.medium(outcome.as_bytes());
                        w.opt64(confirm_by.map(|t| t.0));
                    }
                    How::Failed { requeue, reason } => {
                        w.u8(2);
                        w.u8(u8::from(*requeue));
                        w.medium(reason.as_bytes());
                    }
                    How::Unknown(reason) => {
                        w.u8(3);
                        w.medium(reason.as_bytes());
                    }
                    How::NotStarted(reason) => {
                        w.u8(4);
                        w.medium(reason.as_bytes());
                    }
                }
                w.opt64(*at);
            }
            Record::Resolved {
                message,
                how,
                event,
                at,
            } => {
                w.u8(5);
                w.short(message.as_bytes());
                match how {
                    Decided::Confirm(kind, evidence) => {
                        w.u8(0);
                        w.u8(kind_code(*kind));
                        w.medium(evidence.as_bytes());
                    }
                    Decided::Retry(source) => {
                        w.u8(1);
                        w.u8(source_code(*source));
                    }
                    Decided::Abandon(reason) => {
                        w.u8(2);
                        w.medium(reason.as_bytes());
                    }
                }
                w.u8(u8::from(event.is_some()));
                if let Some((key, fp)) = event {
                    w.short(key.as_bytes());
                    w.0.extend_from_slice(&fp.0);
                }
                w.opt64(*at);
            }
            Record::Lapsed { message } => {
                w.u8(6);
                w.short(message.as_bytes());
            }
            Record::ExpireKey { table, key, done } => {
                w.u8(7);
                w.opt64(*done);
                w.u8(*table);
                encode_op(&Op::Expire { key: key.clone() }, w.0);
            }
            Record::Entry(e) => {
                w.u8(8);
                w.attempt(&e.begin);
                w.u8(state_byte(e.state));
                w.u8(u8::from(e.retried_by.is_some()));
                if let Some(source) = e.retried_by {
                    w.u8(source_code(source));
                }
                w.opt64(e.confirm_by.map(|t| t.0));
                w.medium(e.reason.as_bytes());
                w.medium(&e.checkpoint);
            }
            Record::Meta { forgotten, nonce } => {
                w.u8(9);
                w.opt64(*forgotten);
                w.u64(*nonce);
            }
            Record::Key { table, op } => {
                w.u8(10);
                w.u8(*table);
                encode_op(op, w.0);
            }
            Record::Hold { cause, set } => {
                w.u8(12);
                w.u8(match cause {
                    HoldReason::Torn => 1,
                    HoldReason::Salvaged => 2,
                    HoldReason::MarkReset => 3,
                });
                w.u8(u8::from(*set));
            }
            Record::MarkReset => w.u8(15),
            Record::BeganCommit { message, attempt } => {
                w.u8(13);
                w.short(message.as_bytes());
                w.u8(*attempt);
            }
            Record::ResolvedCommit { message } => {
                w.u8(14);
                w.short(message.as_bytes());
            }
            Record::History(s) => {
                w.u8(11);
                w.short(s.message.as_bytes());
                w.short(s.scope.as_bytes());
                w.u8(state_byte(s.state));
                w.u8(s.attempt);
                w.u64(s.policy_rev);
                w.u8(u8::from(s.confirmation.is_some()));
                if let Some(kind) = s.confirmation {
                    w.u8(kind_code(kind));
                }
                w.medium(s.reason.as_bytes());
                w.medium(&s.meta);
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
    fn opt32(&mut self) -> Result<Option<u32>, DecodeError> {
        Ok(match self.flag()? {
            true => Some(self.u32()?),
            false => None,
        })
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
    fn scope(&mut self) -> Result<Scope, DecodeError> {
        let n = usize::from(self.u8()?);
        Scope::new(self.take(n)?).ok_or(DecodeError::Bad)
    }
    fn key(&mut self) -> Result<Key, DecodeError> {
        let n = usize::from(self.u8()?);
        Key::new(self.take(n)?).ok_or(DecodeError::Bad)
    }
    fn fp(&mut self) -> Result<Fingerprint, DecodeError> {
        Ok(Fingerprint(self.array()?))
    }
    fn medium(&mut self) -> Result<Vec<u8>, DecodeError> {
        let n = usize::from(self.u16()?);
        Ok(self.take(n)?.to_vec())
    }
    fn outcome(&mut self) -> Result<Outcome, DecodeError> {
        let n = usize::from(self.u16()?);
        Outcome::new(self.take(n)?).ok_or(DecodeError::Bad)
    }
    fn state(&mut self) -> Result<EntryState, DecodeError> {
        state_of(self.u8()?).ok_or(DecodeError::Bad)
    }
    fn kind(&mut self) -> Result<ConfirmKind, DecodeError> {
        match self.u8()? {
            0 => Ok(ConfirmKind::Device),
            1 => Ok(ConfirmKind::Person),
            2 => Ok(ConfirmKind::Observation),
            3 => Ok(ConfirmKind::Assumed),
            _ => Err(DecodeError::Bad),
        }
    }
    fn source(&mut self) -> Result<Source, DecodeError> {
        match self.u8()? {
            0 => Ok(Source::Person),
            1 => Ok(Source::Policy),
            _ => Err(DecodeError::Bad),
        }
    }
    fn attempt(&mut self) -> Result<Attempt, DecodeError> {
        Ok(Attempt {
            message: self.key()?,
            fp: self.fp()?,
            scope: self.scope()?,
            blocks: self.flag()?,
            attempt: self.u8()?,
            policy_rev: self.u64()?,
            within_secs: self.opt32()?,
            confirm_within: self.opt32()?,
            meta: self.medium()?,
            published: self.opt64()?,
            nonce: self.u64()?,
        })
    }
    /// The rest of the record, as one idempotency op.
    fn table_op(&mut self) -> Result<(u8, Op), DecodeError> {
        let table = self.u8()?;
        if table > EVENT_KEYS {
            return Err(DecodeError::Bad);
        }
        let op = decode_op(self.0).map_err(|_| DecodeError::Bad)?;
        self.0 = &[];
        Ok((table, op))
    }

    fn body(&mut self, kind: u8) -> Result<Record, DecodeError> {
        Ok(match kind {
            1 => Record::Open { nonce: self.u64()? },
            2 => Record::Began(self.attempt()?),
            3 => Record::Checkpoint {
                message: self.key()?,
                bytes: self.medium()?,
            },
            4 => {
                let message = self.key()?;
                let how = match self.u8()? {
                    0 => How::Confirmed(self.kind()?, self.outcome()?),
                    1 => How::Sent(self.outcome()?, self.time()?),
                    2 => How::Failed {
                        requeue: self.flag()?,
                        reason: self.outcome()?,
                    },
                    3 => How::Unknown(self.outcome()?),
                    4 => How::NotStarted(self.outcome()?),
                    _ => return Err(DecodeError::Bad),
                };
                Record::Ended {
                    message,
                    how,
                    at: self.opt64()?,
                }
            }
            5 => {
                let message = self.key()?;
                let how = match self.u8()? {
                    0 => Decided::Confirm(self.kind()?, self.outcome()?),
                    1 => Decided::Retry(self.source()?),
                    2 => Decided::Abandon(self.outcome()?),
                    _ => return Err(DecodeError::Bad),
                };
                let event = match self.flag()? {
                    true => Some((self.key()?, self.fp()?)),
                    false => None,
                };
                Record::Resolved {
                    message,
                    how,
                    event,
                    at: self.opt64()?,
                }
            }
            6 => Record::Lapsed {
                message: self.key()?,
            },
            7 => {
                let done = self.opt64()?;
                match self.table_op()? {
                    (table, Op::Expire { key }) => Record::ExpireKey { table, key, done },
                    _ => return Err(DecodeError::Bad),
                }
            }
            8 => Record::Entry(EntryRec {
                begin: self.attempt()?,
                state: self.state()?,
                retried_by: match self.flag()? {
                    true => Some(self.source()?),
                    false => None,
                },
                confirm_by: self.time()?,
                reason: self.outcome()?,
                checkpoint: self.medium()?,
            }),
            9 => Record::Meta {
                forgotten: self.opt64()?,
                nonce: self.u64()?,
            },
            10 => match self.table_op()? {
                (table, op @ (Op::Begin { .. } | Op::Complete { .. })) => Record::Key { table, op },
                _ => return Err(DecodeError::Bad),
            },
            11 => Record::History(Summary {
                message: self.key()?,
                scope: self.scope()?,
                state: self.state()?,
                attempt: self.u8()?,
                policy_rev: self.u64()?,
                confirmation: match self.flag()? {
                    true => Some(self.kind()?),
                    false => None,
                },
                reason: self.outcome()?,
                meta: self.medium()?,
            }),
            12 => Record::Hold {
                cause: match self.u8()? {
                    1 => HoldReason::Torn,
                    2 => HoldReason::Salvaged,
                    3 => HoldReason::MarkReset,
                    _ => return Err(DecodeError::Bad),
                },
                set: self.flag()?,
            },
            13 => Record::BeganCommit {
                message: self.key()?,
                attempt: self.u8()?,
            },
            14 => Record::ResolvedCommit {
                message: self.key()?,
            },
            15 => Record::MarkReset,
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

/// The longest a snapshot record of an entry can ever become: every optional
/// field present, the longest message key, scope, reason and checkpoint.
pub(crate) fn worst_entry(max_meta: usize, max_checkpoint: usize) -> usize {
    443 + max_meta + max_checkpoint
}

/// The longest history record.
pub(crate) fn worst_history(max_meta: usize) -> usize {
    372 + max_meta
}

/// The longest key record.
pub(crate) const WORST_KEY: usize = 178;

/// The meta record.
pub(crate) const META: usize = 19;
