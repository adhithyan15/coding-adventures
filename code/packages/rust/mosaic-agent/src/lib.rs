//! # mosaic-agent: how an agent operates a Mosaic screen (UI96 sections 5.4, 5.5)
//!
//! Most people will not be clicking buttons. An agent reads what the screen
//! **means** (the semantic tree) and asks an element to do something by name of
//! action. It never sees pixels and never sends a click or a key.
//!
//! An agent is also not to be trusted: it may be wrong, confused by what it
//! reads, or hostile. So everything it can do passes through here.
//!
//! ```text
//!   composition root ── GrantSpec ──► Grant (sealed, budgeted)
//!                    └─ host, clock, audit ──► AgentSurface (owns the host)
//!                                                   │ bind(grant)
//!   transport (host code) ◄── &mut dyn AgentPort ───┘
//!        │  snapshot()          act(reference, action)
//!      agent (untrusted: it sends numbers and a closed word)
//! ```
//!
//! | Module | Holds |
//! |---|---|
//! | `grant` | [`Grant`], [`GrantSpec`], [`Budget`] |
//! | `surface` | [`AgentSurface`], [`ActOutcome`], [`Snapshot`], [`AgentPort`]: the checks |
//! | `audit` | [`AuditRecord`], [`AuditSink`] |
//! | `host` | [`AgentHost`], [`AgentClock`], [`AgentStamp`] |
//!
//! ## Use
//!
//! ```
//! use mosaic_agent::*;
//! use mosaic_kit::{authored_name, Actor, EventName};
//! use mosaic_semantics::{
//!     ActionKind, ContainerRole, Limits, Node, NodeId, RiskClass, SemanticTree,
//! };
//!
//! struct Screen { tree: SemanticTree, sent: Vec<String> }
//! impl AgentHost for Screen {
//!     fn tree(&self) -> &SemanticTree { &self.tree }
//!     fn binding(&self, _: NodeId) -> Option<EventName> { EventName::new("onSave").ok() }
//!     fn focus(&mut self, _: NodeId, _: &Actor<AgentStamp>) -> Result<(), HostFault> { Ok(()) }
//!     fn dispatch(&mut self, _: NodeId, event: &EventName, actor: &Actor<AgentStamp>)
//!         -> Result<(), HostFault>
//!     {
//!         assert!(matches!(actor, Actor::Agent(_)));
//!         self.sent.push(event.as_str().to_owned());
//!         Ok(())
//!     }
//! }
//! struct Zero;
//! impl AgentClock for Zero {
//!     fn now_millis(&mut self) -> Result<u64, ClockFault> { Ok(0) }
//! }
//! #[derive(Default)]
//! struct Log(Vec<AuditRecord>);
//! impl AuditSink for Log {
//!     fn write(&mut self, record: &AuditRecord) -> Result<(), AuditFault> {
//!         self.0.push(*record);
//!         Ok(())
//!     }
//!     fn finish(&mut self, seq: u64, outcome: Recorded) -> Result<(), AuditFault> {
//!         let record = self.0.iter_mut().find(|r| r.seq == seq).ok_or(AuditFault)?;
//!         record.outcome = outcome;
//!         Ok(())
//!     }
//! }
//!
//! let mut tree = SemanticTree::new(1, Limits::default());
//! let root = tree.insert(None, Node::container(ContainerRole::Group))?;
//! let save = tree.insert(Some(root), Node::button(authored_name!("Save")))?;
//!
//! let mut spec = GrantSpec::read_only(GrantId(7), 1, 60_000, Budget {
//!     acts: 10, snapshots: 10, window_millis: 1_000,
//!     max_snapshot_nodes: 100, max_snapshot_text_bytes: 4096,
//! });
//! spec.actions.push(ActionKind::Invoke);
//! let mut careful = Grant::issue(spec.clone())?;
//! // A button's `invoke` has no declared risk, so it counts as irreversible.
//! spec.max_risk = RiskClass::Irreversible;
//! let mut trusted = Grant::issue(spec)?;
//!
//! let screen = Screen { tree, sent: Vec::new() };
//! let mut surface = AgentSurface::new(screen, Zero, Log::default());
//! assert_eq!(surface.act(&mut careful, save, ActionKind::Invoke)?,
//!            ActOutcome::NeedsConfirmation);
//! assert_eq!(surface.act(&mut trusted, save, ActionKind::Invoke)?, ActOutcome::Done);
//! assert_eq!(surface.host().sent, ["onSave"]);
//! assert_eq!(surface.audit().0.len(), 2);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! This crate is pure: no host service, no global, no `unsafe`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod audit;
mod grant;
mod host;
mod surface;

pub use audit::{AuditFault, AuditRecord, AuditSink, Recorded, Request, RequestedBy, Suppressed};
pub use grant::{Budget, Grant, GrantError, GrantId, GrantSpec, MAX_BUDGET};
pub use host::{AgentClock, AgentHost, AgentStamp, ClockFault, HostFault};
pub use surface::{
    ActFault, ActOutcome, AgentPort, AgentSurface, Bound, Snapshot, SnapshotRefusal,
};
