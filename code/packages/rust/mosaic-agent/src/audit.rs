//! # The audit record: no record, no action (UI96 section 5.5)
//!
//! Every request, granted or refused, leaves one [`AuditRecord`], except
//! repeats of a refusal that costs the agent nothing to repeat: those are
//! counted in the next record ([`AuditRecord::suppressed`]). A record is a
//! few numbers and words from closed sets: no name, no value, no text of any
//! kind, so an agent cannot forge a log line by choosing its words and a
//! secret cannot end up in a log.
//!
//! An action is recorded **before** it is performed:
//!
//! ```text
//!   refused:  write(record: Outcome(why))                        done
//!   allowed:  write(record: Started) ──err──► nothing happens
//!             perform
//!             finish(seq, Outcome(Done) | HostFailed)
//! ```
//!
//! If `finish` fails, the record stays `Started`: the action may have happened
//! and the log says exactly that much.
//!
//! The sink is injected, and bounding what it keeps over time is its job. In
//! one budget window it is sent at most the admitted requests and one refusal
//! of each kind.

use mosaic_semantics::{ActionKind, NodeId, RiskClass, Role};

use crate::grant::GrantId;
use crate::surface::{ActOutcome, SnapshotRefusal};

/// Who made the request. Every request through this surface is an agent's; a
/// person's confirmation will join when there is a `Confirmation` port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RequestedBy {
    /// The agent holding the record's grant.
    Agent,
}

/// What was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Read the granted part of the tree.
    Snapshot,
    /// Do `action` to `target`. The target is what the agent *claimed*.
    Act {
        /// The reference.
        target: NodeId,
        /// The action.
        action: ActionKind,
    },
}

/// What became of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// About to be performed; [`AuditSink::finish`] will say how it went.
    Started,
    /// The answer the agent got to a request to act.
    Outcome(ActOutcome),
    /// The host failed to perform it. It is not retried.
    HostFailed,
    /// A snapshot of this many nodes was served.
    Served(u32),
    /// A snapshot was refused.
    Refused(SnapshotRefusal),
    /// The clock could not be read, so nothing was done.
    ClockFailed,
}

/// One request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    /// Counts up, one per request to one surface.
    pub seq: u64,
    /// Who asked.
    pub actor: RequestedBy,
    /// Under which grant.
    pub grant: GrantId,
    /// What was asked.
    pub request: Request,
    /// The target's role, when the reference named an element the grant covers.
    pub role: Option<Role>,
    /// The action's risk class, when the target offers it.
    pub risk: Option<RiskClass>,
    /// What became of it.
    pub outcome: Recorded,
    /// The time the request was judged at: the injected clock's reading, or
    /// the latest time the grant had already seen if that is later. `None`
    /// when the clock could not be read.
    pub at_millis: Option<u64>,
    /// What the clock actually said. It differs from `at_millis` exactly when
    /// the clock has gone back.
    pub clock_millis: Option<u64>,
    /// How many requests under this grant were refused and **not** recorded
    /// since its last record: repeats of a budget or clock refusal that was.
    /// It stops counting at `u32::MAX`.
    pub suppressed: u32,
}

/// The record could not be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditFault;

/// Where records go. Supplied by the composition root.
pub trait AuditSink {
    /// Add one record. A failure means the request is not carried out.
    fn write(&mut self, record: &AuditRecord) -> Result<(), AuditFault>;
    /// Complete the record `seq`, written as [`Recorded::Started`].
    fn finish(&mut self, seq: u64, outcome: Recorded) -> Result<(), AuditFault>;
}
