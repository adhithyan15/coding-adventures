//! # What the surface needs from a host, and no more
//!
//! The surface owns a host: whatever holds the screen's semantic tree and can
//! carry out an action on it. The composition root moves it in; nobody who
//! holds only an [`AgentPort`](crate::AgentPort) can reach it.

use mosaic_kit::{Actor, EventName};
use mosaic_semantics::{NodeId, SemanticTree};

use crate::grant::GrantId;

/// The surface's stamp: proof that an event was caused through it, and under
/// which grant.
///
/// Its field is private and it has no constructor, so only this crate can make
/// one. It is not `Clone`, and a sink is only ever lent one.
///
/// ```
/// use mosaic_agent::AgentStamp;
/// use mosaic_kit::Actor;
/// fn who(actor: &Actor<AgentStamp>) -> Option<u32> {
///     match actor {
///         Actor::Person | Actor::PersonAtAgentFocus => None,
///         Actor::Agent(stamp) => Some(stamp.grant().0),
///     }
/// }
/// ```
///
/// Outside this crate there is no way to say "an agent did it":
///
/// ```compile_fail,E0451
/// use mosaic_agent::{AgentStamp, GrantId};
/// let forged = AgentStamp { grant: GrantId(1) };
/// ```
///
/// ```compile_fail,E0599
/// use mosaic_agent::AgentStamp;
/// fn replay(stamp: &AgentStamp) -> AgentStamp {
///     stamp.clone()
/// }
/// ```
///
/// ```compile_fail,E0599
/// use mosaic_agent::AgentStamp;
/// let forged = AgentStamp::default();
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct AgentStamp {
    grant: GrantId,
}

impl AgentStamp {
    pub(crate) fn new(grant: GrantId) -> AgentStamp {
        AgentStamp { grant }
    }

    /// The grant the agent acted under.
    pub fn grant(&self) -> GrantId {
        self.grant
    }
}

/// The host could not do it. It carries no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostFault;

/// The screen an agent is let into.
pub trait AgentHost {
    /// The tree as it is now.
    fn tree(&self) -> &SemanticTree;
    /// The event that invoking `id` dispatches, if it dispatches one.
    fn binding(&self, id: NodeId) -> Option<EventName>;
    /// Give `id` keyboard focus on behalf of `actor`, who is always an agent.
    ///
    /// The host **must remember** that an agent put focus there. The mark
    /// lasts until the person places focus **absolutely** (pointing at a
    /// target, or a screen reader moving its cursor), and every key activation
    /// in between is dispatched as [`Actor::PersonAtAgentFocus`].
    ///
    /// A host **must never clear the mark on an activation**: an app may
    /// answer the first with no more than a prompt, and the next Enter, or the
    /// same key repeating, would pass for a person's choice. Nor may it clear
    /// it on relative navigation (Tab, Shift-Tab, arrow keys), since where
    /// that lands depends on where the agent left focus, or on any change the
    /// app makes. Otherwise an agent chooses what a person's Enter does, under
    /// the person's name.
    fn focus(&mut self, id: NodeId, actor: &Actor<AgentStamp>) -> Result<(), HostFault>;
    /// Hand `event` to the app core, saying who caused it. A failure is final:
    /// the surface never retries.
    fn dispatch(
        &mut self,
        id: NodeId,
        event: &EventName,
        actor: &Actor<AgentStamp>,
    ) -> Result<(), HostFault>;
}

/// The surface's source of time.
pub trait AgentClock {
    /// Milliseconds from any fixed origin.
    fn now_millis(&mut self) -> Result<u64, ClockFault>;
}

/// The clock could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockFault;
